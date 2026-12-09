// beat this (the beat and downbeat tracker) rebuilt on burn, so the same code runs on wgpu natively and in the browser.
pub mod analysis;
pub mod decode;
pub mod tracker;
#[cfg(target_arch = "wasm32")]
pub mod web;

// weights come from 01_analyze/export_weights.py: half precision safetensors with every batch norm folded to a scale and shift
use burn::prelude::*;
use burn::tensor::activation::{gelu, sigmoid, softmax};
use burn::tensor::module::conv2d;
use burn::tensor::ops::ConvOptions;
use std::collections::HashMap;

// keep each attention score block under this many floats (128 MB), webgpu caps a single buffer at 128 to 256 MB
const ATTENTION_FLOATS: usize = 32 * 1024 * 1024;

pub struct Weights(HashMap<String, (Vec<usize>, Vec<f32>)>);

pub fn read_weights(bytes: &[u8]) -> Result<Weights, String> {
    let st = safetensors::SafeTensors::deserialize(bytes).map_err(|e| e.to_string())?;
    st.tensors()
        .into_iter()
        .map(|(name, view)| {
            let data = view.data();
            let values: Vec<f32> = match view.dtype() {
                safetensors::Dtype::F16 => data.chunks_exact(2).map(|b| half::f16::from_le_bytes([b[0], b[1]]).to_f32()).collect(),
                safetensors::Dtype::F32 => data.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect(),
                other => return Err(format!("{name}: unsupported dtype {other:?}")),
            };
            Ok((name, (view.shape().to_vec(), values)))
        })
        .collect::<Result<HashMap<_, _>, _>>()
        .map(Weights)
}

impl Weights {
    // a named tensor's shape and values, for fixtures and checks
    pub fn get(&self, name: &str) -> Option<(Vec<usize>, Vec<f32>)> {
        self.0.get(name).cloned()
    }

    fn raw(&self, name: &str) -> Result<&(Vec<usize>, Vec<f32>), String> {
        self.0.get(name).ok_or_else(|| format!("missing weight {name}"))
    }

    fn tensor<const D: usize>(&self, name: &str, device: &Device) -> Result<Tensor<D>, String> {
        let (shape, values) = self.raw(name)?;
        (shape.len() == D).then_some(()).ok_or_else(|| format!("{name}: expected rank {D}, got {shape:?}"))?;
        Ok(Tensor::from_data(TensorData::new(values.clone(), shape.clone()), device))
    }
}

// weight is kept transposed to (in, out) so the forward pass is one matmul
struct Linear {
    w: Tensor<2>,
    b: Option<Tensor<1>>,
}

fn linear(w: &Weights, prefix: &str, bias: bool, device: &Device) -> Result<Linear, String> {
    Ok(Linear { w: w.tensor::<2>(&format!("{prefix}.weight"), device)?.transpose(), b: if bias { Some(w.tensor(&format!("{prefix}.bias"), device)?) } else { None } })
}

impl Linear {
    fn forward<const D: usize>(&self, x: Tensor<D>) -> Tensor<D> {
        let dims = x.dims();
        let rows = dims[..D - 1].iter().product::<usize>();
        let y = x.reshape([rows, dims[D - 1]]).matmul(self.w.clone());
        let y = match &self.b {
            Some(b) => y + b.clone().unsqueeze_dim::<2>(0),
            None => y,
        };
        let mut out = dims;
        out[D - 1] = self.w.dims()[1];
        y.reshape(out)
    }
}

// x / |x| * sqrt(d) * gamma over the last dim, like F.normalize in the reference
struct RmsNorm {
    gamma: Tensor<1>,
}

impl RmsNorm {
    fn forward(&self, x: Tensor<3>) -> Tensor<3> {
        let d = self.gamma.dims()[0];
        let norm = x.clone().powf_scalar(2.0).sum_dim(2).sqrt().clamp_min(1e-12);
        (x / norm).mul_scalar((d as f32).sqrt()) * self.gamma.clone().reshape([1, 1, d])
    }
}

fn rms(w: &Weights, name: &str, device: &Device) -> Result<RmsNorm, String> {
    Ok(RmsNorm { gamma: w.tensor(name, device)? })
}

// rotary position embedding with interleaved pairs, as rotary_embedding_torch does it: t cos + rotate_half(t) sin
fn rotary(t: Tensor<4>, freqs: &[f32]) -> Tensor<4> {
    let [b, h, n, d] = t.dims();
    let device = t.device();
    let angles: Vec<f32> = (0..n).flat_map(|p| (0..d).map(move |j| p as f32 * freqs[j / 2])).collect();
    let table = |f: fn(f32) -> f32| Tensor::<2>::from_data(TensorData::new(angles.iter().map(|&a| f(a)).collect::<Vec<_>>(), [n, d]), &device).reshape([1, 1, n, d]);
    let pairs = t.clone().reshape([b, h, n, d / 2, 2]);
    let (x1, x2) = (pairs.clone().slice(s![.., .., .., .., 0..1]), pairs.slice(s![.., .., .., .., 1..2]));
    let rotated = Tensor::cat(vec![x2.neg(), x1], 4).reshape([b, h, n, d]);
    t * table(f32::cos) + rotated * table(f32::sin)
}

struct Attention {
    heads: usize,
    norm: RmsNorm,
    qkv: Linear,
    gates: Linear,
    out: Linear,
    freqs: Vec<f32>,
}

fn attention(w: &Weights, p: &str, device: &Device) -> Result<Attention, String> {
    let gates = linear(w, &format!("{p}.to_gates"), true, device)?;
    Ok(Attention {
        heads: gates.w.dims()[1],
        norm: rms(w, &format!("{p}.norm.gamma"), device)?,
        qkv: linear(w, &format!("{p}.to_qkv"), false, device)?,
        gates,
        out: linear(w, &format!("{p}.to_out.0"), false, device)?,
        freqs: w.raw(&format!("{p}.rotary_embed.freqs"))?.1.clone(),
    })
}

impl Attention {
    fn forward(&self, x: Tensor<3>) -> Tensor<3> {
        let [b, n, _] = x.dims();
        let h = self.heads;
        let xn = self.norm.forward(x);
        let d = self.qkv.w.dims()[1] / 3 / h;
        let qkv = self.qkv.forward(xn.clone()).reshape([b, n, 3, h, d]).permute([2, 0, 3, 1, 4]);
        let part = |i: usize| qkv.clone().slice(s![i..i + 1]).reshape([b, h, n, d]);
        let (q, k, v) = (rotary(part(0), &self.freqs), rotary(part(1), &self.freqs), part(2));
        // softmax(q k^T / sqrt(d)) v, a few batch rows at a time so the score block stays under the buffer limit
        let rows = (ATTENTION_FLOATS / (h * n * n)).max(1);
        let scale = (d as f32).powf(-0.5);
        let blocks: Vec<Tensor<4>> = (0..b)
            .step_by(rows)
            .map(|s| {
                let e = (s + rows).min(b);
                let take = |t: &Tensor<4>| t.clone().slice(s![s..e]).reshape([(e - s) * h, n, d]);
                let scores = softmax(take(&q).matmul(take(&k).swap_dims(1, 2)).mul_scalar(scale), 2);
                scores.matmul(take(&v)).reshape([e - s, h, n, d])
            })
            .collect();
        let gates = sigmoid(self.gates.forward(xn)).permute([0, 2, 1]).unsqueeze_dim::<4>(3);
        let out = (Tensor::cat(blocks, 0) * gates).permute([0, 2, 1, 3]).reshape([b, n, h * d]);
        self.out.forward(out)
    }
}

struct FeedForward {
    norm: RmsNorm,
    up: Linear,
    down: Linear,
}

fn feed_forward(w: &Weights, p: &str, device: &Device) -> Result<FeedForward, String> {
    Ok(FeedForward { norm: rms(w, &format!("{p}.net.0.gamma"), device)?, up: linear(w, &format!("{p}.net.1"), true, device)?, down: linear(w, &format!("{p}.net.4"), true, device)? })
}

impl FeedForward {
    fn forward(&self, x: Tensor<3>) -> Tensor<3> {
        self.down.forward(gelu(self.up.forward(self.norm.forward(x))))
    }
}

// a folded batch norm, one scale and shift per channel along dim 1
struct Affine {
    scale: Tensor<1>,
    shift: Tensor<1>,
}

fn affine(w: &Weights, p: &str, device: &Device) -> Result<Affine, String> {
    Ok(Affine { scale: w.tensor(&format!("{p}.scale"), device)?, shift: w.tensor(&format!("{p}.shift"), device)? })
}

impl Affine {
    fn forward<const D: usize>(&self, x: Tensor<D>) -> Tensor<D> {
        let mut shape = [1; D];
        shape[1] = self.scale.dims()[0];
        x * self.scale.clone().reshape(shape) + self.shift.clone().reshape(shape)
    }
}

// attention and feed forward across frequencies, then across time, on a (batch, channels, freqs, time) map
struct Partial {
    attn_f: Attention,
    ff_f: FeedForward,
    attn_t: Attention,
    ff_t: FeedForward,
}

impl Partial {
    fn forward(&self, x: Tensor<4>) -> Tensor<4> {
        let [b, c, f, t] = x.dims();
        let x = x.permute([0, 3, 2, 1]).reshape([b * t, f, c]);
        let x = x.clone() + self.attn_f.forward(x);
        let x = x.clone() + self.ff_f.forward(x);
        let x = x.reshape([b, t, f, c]).permute([0, 2, 1, 3]).reshape([b * f, t, c]);
        let x = x.clone() + self.attn_t.forward(x);
        let x = x.clone() + self.ff_t.forward(x);
        x.reshape([b, f, t, c]).permute([0, 3, 1, 2])
    }
}

struct Block {
    partial: Partial,
    conv: Tensor<4>,
    norm: Affine,
}

pub struct BeatThis {
    stem_norm: Affine,
    stem_conv: Tensor<4>,
    stem_out: Affine,
    blocks: Vec<Block>,
    project: Linear,
    layers: Vec<(Attention, FeedForward)>,
    norm: RmsNorm,
    head: Linear,
}

pub fn load(w: &Weights, device: &Device) -> Result<BeatThis, String> {
    let block = |i: usize| -> Result<Block, String> {
        let p = format!("frontend.blocks.{i}");
        Ok(Block {
            partial: Partial {
                attn_f: attention(w, &format!("{p}.partial.attnF"), device)?,
                ff_f: feed_forward(w, &format!("{p}.partial.ffF"), device)?,
                attn_t: attention(w, &format!("{p}.partial.attnT"), device)?,
                ff_t: feed_forward(w, &format!("{p}.partial.ffT"), device)?,
            },
            conv: w.tensor(&format!("{p}.conv2d.weight"), device)?,
            norm: affine(w, &format!("{p}.norm"), device)?,
        })
    };
    let layer = |i: usize| -> Result<(Attention, FeedForward), String> {
        Ok((attention(w, &format!("transformer_blocks.layers.{i}.0"), device)?, feed_forward(w, &format!("transformer_blocks.layers.{i}.1"), device)?))
    };
    Ok(BeatThis {
        stem_norm: affine(w, "frontend.stem.bn1d", device)?,
        stem_conv: w.tensor("frontend.stem.conv2d.weight", device)?,
        stem_out: affine(w, "frontend.stem.bn2d", device)?,
        blocks: (0..3).map(block).collect::<Result<_, _>>()?,
        project: linear(w, "frontend.linear", true, device)?,
        layers: (0..6).map(layer).collect::<Result<_, _>>()?,
        norm: rms(w, "transformer_blocks.norm.gamma", device)?,
        head: linear(w, "task_heads.beat_downbeat_lin", true, device)?,
    })
}

impl BeatThis {
    // (batch, frames, 128 mel bins) in, beat and downbeat logits of shape (batch, frames) out
    pub fn forward(&self, spect: Tensor<3>) -> (Tensor<2>, Tensor<2>) {
        let [b, t, _] = spect.dims();
        let x = self.stem_norm.forward(spect.swap_dims(1, 2)).unsqueeze_dim::<4>(1);
        let x = gelu(self.stem_out.forward(conv2d(x, self.stem_conv.clone(), None, ConvOptions::new([4, 1], [0, 1], [1, 1], 1))));
        let x = self.blocks.iter().fold(x, |x, blk| gelu(blk.norm.forward(conv2d(blk.partial.forward(x), blk.conv.clone(), None, ConvOptions::new([2, 1], [0, 1], [1, 1], 1)))));
        let [_, c, f, _] = x.dims();
        let x = self.project.forward(x.permute([0, 3, 1, 2]).reshape([b, t, c * f]));
        let x = self.layers.iter().fold(x, |x, (attn, ff)| {
            let x = attn.forward(x.clone()) + x;
            ff.forward(x.clone()) + x
        });
        let out = self.head.forward(self.norm.forward(x));
        let downbeat = out.clone().slice(s![.., .., 1..2]).reshape([b, t]);
        // the sum head: beats are beat plus downbeat evidence
        let beat = out.slice(s![.., .., 0..1]).reshape([b, t]) + downbeat.clone();
        (beat, downbeat)
    }
}
