# /// script
# requires-python = ">=3.11"
# dependencies = ["rebound==4.6.0"]
# ///
"""Run paired continuations using the same REBOUND setup as the stability study."""

import argparse
import json
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

from stability import GIANT, THRESHOLD, controls, long_run, write


def integrate(job):
    record, minimum, resolution = job
    if minimum is None:
        return list(controls(record))
    # Match the previous 10 kyr test on counted planets. Test the giant
    # subsystem for ten times as long; results include both checkpoints.
    rows = []
    for row in long_run(record, minimum, resolution):
        rows.append(row)
        if row["target_years"] == 100_000:
            break
    return rows


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=["precision", "disks", "followup"])
    parser.add_argument("input", type=Path)
    parser.add_argument("--workers", type=int, default=3)
    args = parser.parse_args()
    records = json.loads(args.input.read_text())
    if args.mode == "precision":
        assert len(records) == 7
        jobs = [(r, None, 0) for r in records]
    else:
        assert len(records) == (12 if args.mode == "disks" else 8)
        # No mutual perturbations are possible in a one-planet reduction.
        jobs = [
            (r, mass, steps)
            for mass in (THRESHOLD, GIANT)
            for r in records
            if sum(p["mass_me"] >= mass for p in r["cutoff"]["particles"]) >= 2
            for steps in (40, 80, 0)
        ]
    with ProcessPoolExecutor(max_workers=args.workers) as pool:
        rows = (row for results in pool.map(integrate, jobs) for row in results)
        write(f"balance-{args.mode}.csv", rows)


if __name__ == "__main__":
    main()
