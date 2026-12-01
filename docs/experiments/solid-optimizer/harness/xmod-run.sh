#!/bin/bash
# run.sh <app> <variant>   variant: off|local|module|pkgs|chunk|chunkpkgs
set -u
app=$1; v=$2; S=/Users/thomas/dev/scratch-xmod; R=$S/results/$app/$v; rm -rf $R; mkdir -p $R
case $app in
  smail) dir=$S/smail; out=dist/client; pkgs=@solidjs/router; hydr=1;;
  codeimage) dir=$S/codeimage/apps/codeimage; out=dist; pkgs=@kobalte/core,@codeui/solid,@solidjs/router; hydr=0;;
  kobalte) dir=$S/kobalte/apps/docs; out=dist; pkgs=@kobalte/solidbase,@kobalte/core,@solidjs/router; hydr=1;;
  primitives) dir=$S/primitives/site; out=dist/client; pkgs=@kobalte/solidbase,@kobalte/core,@solidjs/router; hydr=1;;
esac
env=(XMOD_NOREPORT=${NOREPORT:-} XMOD=$v XMOD_PKGS=$pkgs XMOD_REPORT=$R/report.jsonl)
[ $v = local ] && env+=(XMOD=module XMOD_NOCOPY=1)
[ $v = chunk ] || [ $v = chunkpkgs ] && [ $hydr = 1 ] && env+=(XMOD_FORCE_CHUNK=1)
cd $dir && rm -rf dist .output .netlify node_modules/.vite
t0=$(python3 -c 'import time;print(time.time())')
env "${env[@]}" perl -e 'alarm shift; exec @ARGV' 900 pnpm exec vite build > $R/build.log 2>&1; ec=$?
t1=$(python3 -c 'import time;print(time.time())')
echo "{\"exit\":$ec,\"wall\":$(python3 -c "print(round($t1-$t0,2))")}" > $R/meta.json
cp -R $out $R/client
cat $R/meta.json
