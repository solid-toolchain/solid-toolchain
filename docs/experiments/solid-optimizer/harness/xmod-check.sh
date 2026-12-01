#!/bin/bash
# check.sh <app> <routes> <variants...>
app=$1; routes=$2; shift 2; port=4710
for v in "$@"; do
  d=/Users/thomas/dev/scratch-xmod/results/$app/$v/client; [ -d $d ] || { echo "$app $v: no build"; continue; }
  node serve.mjs $d $port > /dev/null 2>&1 & sp=$!; sleep 0.5
  echo "--- $app $v"; node probe.mjs http://localhost:$port "$routes" ../results/$app/$v/probe.json 2>&1 | head -20
  kill $sp; wait $sp 2>/dev/null; port=$((port+1))
done
