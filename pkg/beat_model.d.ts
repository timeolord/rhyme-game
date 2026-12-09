/* tslint:disable */
/* eslint-disable */

export function analyze(progress: Function): Promise<string>;

export function decode(bytes: Uint8Array | number[]): object;

export function id(bytes: Uint8Array | number[]): string;

export function init(weights: Uint8Array | number[], allow_gpu: boolean): Promise<string>;

export function version(): string;

export type InitInput = RequestInfo | URL | Response | BufferSource | WebAssembly.Module;

export interface InitOutput {
    readonly memory: WebAssembly.Memory;
    readonly analyze: (a: any) => any;
    readonly decode: (a: number, b: number) => [number, number, number];
    readonly id: (a: number, b: number) => [number, number];
    readonly init: (a: number, b: number, c: number) => any;
    readonly version: () => [number, number, number, number];
    readonly wasm_bindgen_8fba5011f9ff455e___convert__closures_____invoke___js_sys_734f39c71445a96b___Function_fn_wasm_bindgen_8fba5011f9ff455e___JsValue_____wasm_bindgen_8fba5011f9ff455e___sys__Undefined___js_sys_734f39c71445a96b___Function_fn_wasm_bindgen_8fba5011f9ff455e___JsValue_____wasm_bindgen_8fba5011f9ff455e___sys__Undefined_______true_: (a: number, b: number, c: any, d: any) => void;
    readonly wasm_bindgen_8fba5011f9ff455e___convert__closures_____invoke___wasm_bindgen_8fba5011f9ff455e___JsValue__core_51d575d64a48fcf___result__Result_____wasm_bindgen_8fba5011f9ff455e___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_8fba5011f9ff455e___convert__closures_____invoke___wasm_bindgen_8fba5011f9ff455e___sys__JsNullable_wgpu_3aaf0a8fe127f314___backend__webgpu__webgpu_sys__gen_GpuError__GpuError___core_51d575d64a48fcf___result__Result_____wasm_bindgen_8fba5011f9ff455e___JsError___true_: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_8fba5011f9ff455e___convert__closures_____invoke___wasm_bindgen_8fba5011f9ff455e___sys__JsNullable_wgpu_3aaf0a8fe127f314___backend__webgpu__webgpu_sys__gen_GpuError__GpuError___core_51d575d64a48fcf___result__Result_____wasm_bindgen_8fba5011f9ff455e___JsError___true__10: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_8fba5011f9ff455e___convert__closures_____invoke___wasm_bindgen_8fba5011f9ff455e___sys__JsNullable_wgpu_3aaf0a8fe127f314___backend__webgpu__webgpu_sys__gen_GpuError__GpuError___core_51d575d64a48fcf___result__Result_____wasm_bindgen_8fba5011f9ff455e___JsError___true__11: (a: number, b: number, c: any) => [number, number];
    readonly wasm_bindgen_8fba5011f9ff455e___convert__closures_____invoke___wgpu_3aaf0a8fe127f314___backend__webgpu__webgpu_sys__gen_GpuDeviceLostInfo__GpuDeviceLostInfo______true_: (a: number, b: number, c: any) => void;
    readonly wasm_bindgen_8fba5011f9ff455e___convert__closures_____invoke___wgpu_3aaf0a8fe127f314___backend__webgpu__webgpu_sys__gen_GpuDeviceLostInfo__GpuDeviceLostInfo______true__9: (a: number, b: number, c: any) => void;
    readonly __wbindgen_malloc_command_export: (a: number, b: number) => number;
    readonly __wbindgen_realloc_command_export: (a: number, b: number, c: number, d: number) => number;
    readonly __wbindgen_free_command_export: (a: number, b: number, c: number) => void;
    readonly __wbindgen_exn_store_command_export: (a: number) => void;
    readonly __externref_table_alloc_command_export: () => number;
    readonly __wbindgen_externrefs: WebAssembly.Table;
    readonly __wbindgen_destroy_closure_command_export: (a: number, b: number) => void;
    readonly __externref_table_dealloc_command_export: (a: number) => void;
    readonly __wbindgen_start: () => void;
}

export type SyncInitInput = BufferSource | WebAssembly.Module;

/**
 * Instantiates the given `module`, which can either be bytes or
 * a precompiled `WebAssembly.Module`.
 *
 * @param {{ module: SyncInitInput }} module - Passing `SyncInitInput` directly is deprecated.
 *
 * @returns {InitOutput}
 */
export function initSync(module: { module: SyncInitInput } | SyncInitInput): InitOutput;

/**
 * If `module_or_path` is {RequestInfo} or {URL}, makes a request and
 * for everything else, calls `WebAssembly.instantiate` directly.
 *
 * @param {{ module_or_path: InitInput | Promise<InitInput> }} module_or_path - Passing `InitInput` directly is deprecated.
 *
 * @returns {Promise<InitOutput>}
 */
export default function __wbg_init (module_or_path?: { module_or_path: InitInput | Promise<InitInput> } | InitInput | Promise<InitInput>): Promise<InitOutput>;
