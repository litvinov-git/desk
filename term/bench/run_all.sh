#!/usr/bin/env bash
# The whole set, about 30 minutes. Needs cctl grants inspect, windows and input; no keyboard use meanwhile.
cd "$(dirname "$0")" && mkdir -p results
python3 keys.py 4 100 --out results/keys.json > results/keys.txt 2> results/keys.err
python3 startup.py 100 --out results/startup.json > results/startup.txt 2> results/startup.err
python3 startup.py 100 --debug --out results/startup-debug.json > results/startup-debug.txt 2> results/startup-debug.err
echo done > results/done
