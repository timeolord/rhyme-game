#!/usr/bin/env -S fish --no-config
# builds the site and commits it to the gh-pages branch, which github pages serves at www.melkyway.ca/rhyme-game
# (project pages share the user site's custom domain). main never carries build output.
# usage from the workspace root: 04_web/deploy.fish [--push]
set root (path dirname (path dirname (path resolve (status filename))))
if not set -q IN_NIX_SHELL
    exec nix develop $root -c fish --no-config $root/04_web/deploy.fish $argv
end
cd $root
04_web/build_site.fish; or exit 1
set source (git rev-parse --short HEAD)
set tree (mktemp -d)
# a worktree for gh-pages, starting it as an orphan branch the first time
if git show-ref --quiet refs/heads/gh-pages
    git worktree add --quiet $tree gh-pages; or exit 1
else
    git worktree add --quiet --detach $tree; or exit 1
    git -C $tree switch --quiet --orphan gh-pages; or exit 1
end
git -C $tree rm -r --quiet --ignore-unmatch .
cp -r 04_web/output/web/. $tree/
# no jekyll processing, serve the files as they are
touch $tree/.nojekyll
git -C $tree add -A
if git -C $tree diff --cached --quiet
    echo "site unchanged"
else
    git -C $tree commit --quiet -m "deploy site built from $source"; or exit 1
    echo "committed the site build to gh-pages"
end
if contains -- --push $argv
    git -C $tree push origin gh-pages; or exit 1
end
git worktree remove --force $tree
