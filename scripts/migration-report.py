"""Check paired native experiments and generate public data for /physics.

Run with a directory of CSVs named as in README.md. The header and row order
of the published data do not depend on worker completion order.
"""

import csv
import sys
from itertools import product
from math import isfinite, sqrt
from pathlib import Path
from statistics import mean, median, variance


def read(folder, name, fields, expected):
    with (folder / (name + ".csv")).open() as f:
        records = {}
        for row in csv.DictReader(f):
            key = tuple(row[k] for k in fields)
            if key in records or not all(row.values()):
                raise ValueError(f"Duplicate or incomplete row {name} {key}")
            for field, value in row.items():
                if field not in ("trial", "physical_contact") and not isfinite(
                    float(value)
                ):
                    raise ValueError(f"Non-finite {field} in {name} {key}")
            records[key] = row
    if set(records) != expected:
        raise ValueError(f"Unmatched runs in {name}: {len(records)} of {len(expected)}")
    return records


def write(name, rows):
    with (Path("static/data") / (name + ".csv")).open("w", newline="") as f:
        writer = csv.DictWriter(f, fieldnames=list(rows[0]), lineterminator="\n")
        writer.writeheader()
        writer.writerows(rows)


def sweep(folder):
    rows = []
    for name, duration, count, steps, seeds in [
        ("run", 114, 64, 48, 6),
        ("refined", 114, 64, 96, 6),
        ("extended", 1140, 64, 48, 6),
        ("resolved", 114, 4087, 48, 1),
    ]:
        expected = set(
            product(map(str, range(7007, 7007 + seeds)), "12", ["false", "true"])
        )
        keys = ("seed", "giants", "physical_contact")
        runs = read(folder, name, keys, expected)
        for k in sorted(runs):
            r = runs[k]
            if (
                float(r["orbital_years"]),
                int(r["planetesimals"]),
                int(r["steps_per_orbit"]),
            ) != (duration, count, steps):
                raise ValueError(f"Unexpected sweep parameters {name} {k}")
            fate = [
                float(r[key])
                for key in (
                    "interior",
                    "exterior",
                    "giant",
                    "star",
                    "ejected",
                    "unresolved",
                    "debris",
                )
            ]
            if (
                min(fate) < 0
                or abs(sum(fate) - 24.81) > 1e-6
                or abs(float(r["residual"])) > 1e-8
            ):
                raise ValueError(f"Unbalanced sweep {name} {k}")
            rows.append(dict(cavity="control" if name == "resolved" else "radial", **r))
        for g, physical in product("12", ["false", "true"]):
            values = [
                float(r["exterior"]) for k, r in runs.items() if k[1:] == (g, physical)
            ]
            print(
                name,
                g,
                physical,
                "exterior mean",
                round(mean(values), 3),
                "range",
                min(values),
                max(values),
            )
    write("fogg-nelson", rows)


def giants(folder):
    trials = [
        "Reference",
        "QuarterMigration",
        "PhysicalContact",
        "HalfDamping",
        "WiderTrap",
        "TwiceOrbitalTime",
        "HalfStep",
    ]
    expected = set(product(trials, [str(20260303 + k * 7919) for k in range(6)]))
    rows = []
    for name in ["radial", "trials"]:
        runs = read(folder, name, ("trial", "seed"), expected)
        for k in sorted(runs):
            r = runs[k]
            if abs(float(r["age_myr"]) - 40) > 0.001:
                raise ValueError(f"Unmatched age {name} {k}")
            rows.append(dict(cavity="control" if name == "trials" else "radial", **r))
        for trial in trials:
            group = [r for (t, _), r in runs.items() if t == trial]
            print(
                name,
                trial,
                "median AU",
                median(float(r["inner_giant_au"]) for r in group),
                "multi",
                sum(int(r["giants"]) > 1 for r in group),
                "mergers",
                sum(int(r["giant_mergers"]) for r in group),
            )
    write("giants", rows)


def population(folder):
    rates = ("0.5", "1", "2")
    expected = set(product(map(str, range(150000000, 150001002)), rates))
    current, control = (
        read(folder, n, ("seed", "migration"), expected) for n in ("updated", "screen")
    )
    params = ("star_msun", "disk_mmsn", "metallicity", "lifetime_myr", "alpha")
    metrics = ("giants", "hot_giants", "hz_axis", "hz_entire")
    rows = []
    for k in sorted(expected):
        r = current[k].copy()
        for source in (current[k], control[k]):
            if (
                any(source[p] != current[k[0], "1"][p] for p in params)
                or float(source["age_myr"]) != 5.55
            ):
                raise ValueError(f"Mismatched disk or age {k}")
            if (
                int(source["hz_entire"]) > int(source["hz_axis"])
                or int(source["hot_giants"]) > int(source["giants"])
                or float(source["max_residual_me"]) >= 1e-6
            ):
                raise ValueError(f"Invalid census or budget {k}")
        for p in metrics:
            r["control_" + p] = control[k][p]
        rows.append(r)
    for rate in rates:
        sample = [r for r in rows if r["migration"] == rate]
        print("migration", rate, "systems, giant, hot, axis, full, median local solids")
        for label, keep in [
            ("all", lambda r: True),
            ("M", lambda r: float(r["star_msun"]) < 0.6),
            ("FGK", lambda r: float(r["star_msun"]) >= 0.6),
            ("subsolar", lambda r: float(r["metallicity"]) < 1),
            ("solar+", lambda r: float(r["metallicity"]) >= 1),
            ("light", lambda r: float(r["disk_mmsn"]) < 1),
            ("heavy", lambda r: float(r["disk_mmsn"]) >= 1),
        ]:
            group = [r for r in sample if keep(r)]
            print(
                label,
                len(group),
                *[sum(int(r[m]) > 0 for r in group) for m in metrics],
                round(
                    median(
                        float(r["hz_small_me"]) + float(r["hz_pebbles_me"])
                        for r in group
                    ),
                    4,
                ),
            )
        for m in metrics:
            print(
                "control to radial",
                m,
                "gained",
                sum(int(r[m]) > 0 and int(r["control_" + m]) == 0 for r in sample),
                "lost",
                sum(int(r[m]) == 0 and int(r["control_" + m]) > 0 for r in sample),
            )
    for m in metrics:
        weak = {r["seed"] for r in rows if r["migration"] == "0.5" and int(r[m]) > 0}
        strong = {r["seed"] for r in rows if r["migration"] == "2" and int(r[m]) > 0}
        print(m, "weak only", len(weak - strong), "strong only", len(strong - weak))
        # Pair within each disk, then hold the chosen 2:1 host mix fixed.
        groups = [[], []]
        for r in rows:
            if r["migration"] == "1":
                seed = r["seed"]
                groups[int(float(r["star_msun"]) < 0.6)].append(
                    int(seed in strong) - int(seed in weak)
                )
        n = sum(map(len, groups))
        change = sum(map(sum, groups)) / n
        se = sqrt(sum(len(g) * variance(g) for g in groups)) / n
        print(f"{m} change in percentage points {100*change:.2f} ± {100*se:.2f} SE")
    print("max residual", max(float(r["max_residual_me"]) for r in rows))
    write("migration", rows)


if __name__ == "__main__":
    folder = Path(sys.argv[1])
    sweep(folder)
    giants(folder)
    population(folder)
