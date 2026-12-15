"""Paired Discovery experiments and an independent, two-stage population sample."""

import csv
import json
import math
import statistics as stats
import sys
from collections import defaultdict
from pathlib import Path

from census_report import DATA, export, wilson
from growth_report import link, rows

START = 210_000_000
SIZE = 5004
BLIND = range(START + SIZE - 120, START + SIZE)
COMPARE = [i for i in range(189_000_000, 189_000_072) if i % 3 != 2]


def plan(survivors=None, rings=None):
    # Reuse two *selected* panels, never pooled with the independent validation rows.
    with (DATA / "growth.csv").open() as f:
        panel = list(csv.DictReader(f))

    def seeds(phase):
        return sorted({int(r["seed"]) for r in panel if r["phase"] == phase})

    def group(label, ids, profiles, ages=(5.55,), **options):
        for seed in ids:
            for profile in profiles.split():
                yield dict(
                    phase=label,
                    scenario="discovery",
                    profile=profile,
                    seed=seed,
                    ages=list(ages),
                    **options,
                )

    yield from group("migration", seeds("drift"), "gradient trapped balanced receding")
    yield from group("moderate", seeds("drift"), "trapped balanced", migration=0.2)
    yield from group("outer", seeds("cores"), "structured balanced")
    yield from group(
        "compare",
        COMPARE,
        "standard structured trapped balanced evolution receding",
        inventory=True,
    )
    yield from group("screen", range(START, BLIND.start), "standard", (1.85,))
    yield from group("holdout", BLIND, "standard", (1.85, 5.55), inventory=True)
    yield from group("holdout", BLIND, "structured", inventory=True)
    yield from group("holdout", [i for i in BLIND if i % 3 != 2], "trapped", inventory=True)

    if survivors is None or rings is None:
        with (DATA / "frontiers.csv").open() as f:
            archive = list(csv.DictReader(f))
        survivors = [int(r["seed"]) for r in archive if r["phase"] == "screen" and int(r["wide"])]
        rings = [
            int(r["seed"])
            for r in archive
            if r["phase"] == "holdout" and r["profile"] == "structured" and int(r["wide"])
        ]
    for seed in sorted(survivors):
        yield from group("survival", [seed], "standard", (22.2,) if seed in BLIND else (5.55, 22.2))
    yield from group("rings", sorted(rings), "structured", (22.2,))


def replay(r):
    url = link(r)
    if r["phase"] == "moderate":
        url += "&mig=0.2"
    return url


def key(r):
    return (r["phase"], r["profile"], r["seed"], r["age"])


def measure(paths):
    data = rows(paths)
    # A continuation can be computed separately from the early screen.
    # Require the same fingerprint before keeping just one row.
    early = {}
    for r in data:
        if r["age"] == 1.85:
            assert r["phase"] in ("screen", "holdout") and r["profile"] == "standard"
            r["phase"] = "screen"
            assert early.setdefault(r["seed"], r) == r
    data = [*early.values(), *(r for r in data if r["age"] != 1.85)]
    rings = [
        r["seed"]
        for r in data
        if r["phase"] == "holdout" and r["profile"] == "structured" and r["wide"]
    ]
    planned = {
        (j["phase"] if a > 1.85 else "screen", j["profile"], j["seed"], a)
        for j in plan([i for i, r in early.items() if r["wide"]], rings)
        for a in j["ages"]
    }
    actual = {key(r) for r in data}
    if actual != planned or len(data) != len(planned):
        raise ValueError(
            f"Expected {len(planned)} unique snapshots, missing {len(planned - actual)}, extra {len(actual - planned)}"
        )
    disks = {}
    for r in data:
        disk = tuple(r[k] for k in ("star", "disk", "z", "lifetime", "alpha"))
        assert disks.setdefault(r["seed"], disk) == disk
        assert r["migration"] == (
            0.2 if r["phase"] == "moderate" else 1.0 if r["star"] < 0.6 else 0.5
        )
        assert r["level"] == 0
    return sorted(data, key=key)


def inventory(paths, data):
    # Extra telemetry is intentionally collected only for the comparison and blind panels.
    raw = {}
    for p in paths:
        with p.open() as f:
            for line in f:
                j = json.loads(line)
                for s in j["results"]:
                    if j["job"]["phase"] in ("compare", "holdout") and s["age"] == 5.55:
                        raw[
                            j["job"]["phase"], j["config"]["profile"], j["config"]["seed"], s["age"]
                        ] = s["inventory"]
    with open("frontiers-inventory.csv", "w", newline="") as f:
        w = csv.writer(f, lineterminator="\n")
        w.writerow(
            [
                "row",
                "id",
                "iron_pct",
                "silicate_pct",
                "xuv_me",
                "birth_au",
                "lineage_impacts",
                "temperature_k",
            ]
        )
        for i, r in enumerate(data, 1):
            if r["phase"] not in ("compare", "holdout"):
                continue
            for body, vals in zip(r["bodies"], raw[key(r)], strict=True):
                assert vals[0] == body.id and all(math.isfinite(n) for n in vals)
                assert abs(100 - body.water - body.gas - vals[1] - vals[2]) < 1e-6 and vals[3] >= 0
                w.writerow([i, *vals])


def retention(data):
    def ids(r):
        return {b.id for b in r["bodies"] if 8 <= b.axis < 32 and 30 <= b.mass <= 6000}

    for model, ages in (("standard", (1.85, 5.55, 22.2)), ("structured", (5.55, 22.2))):
        cohort = {
            r["seed"]: ids(r)
            for r in data
            if r["age"] == ages[0]
            and r["phase"] in ("screen", "holdout")
            and r["profile"] == model
            and r["wide"]
        }
        for age in ages:
            sample = [
                r for r in data if r["age"] == age and r["seed"] in cohort and r["profile"] == model
            ]
            assert len(sample) == len(cohort)
            kept = [ids(r) & cohort[r["seed"]] for r in sample]
            print(
                "Survival",
                model,
                age,
                len(sample),
                "original giants",
                sum(map(len, cohort.values())),
                "originals retained",
                sum(map(len, kept)),
                "hosts retaining any",
                sum(map(bool, kept)),
                "any wide hosts",
                sum(r["wide"] > 0 for r in sample),
                "total wide",
                sum(r["wide"] for r in sample),
                "gas off",
                sum(r["post"] != "" for r in sample),
                "orbital years",
                round(min(r["years"] for r in sample)),
                round(max(r["years"] for r in sample)),
            )
            inside = missing = 0
            for r, original in zip(sample, kept, strict=True):
                initial = cohort[r["seed"]]
                inside += sum(b.id in initial and b.axis < 8 for b in r["bodies"])
                missing += len(initial - {b.id for b in r["bodies"]})
                if r["wide"] and not original:
                    print(
                        "Replacement only",
                        model,
                        age,
                        r["seed"],
                        sorted(cohort[r["seed"]]),
                        sorted(ids(r)),
                    )
            print("Original IDs inside 8 AU", inside, "absent from chart", missing)


def projection(data):
    # Reweight the two host bins in the same proportions as the CLS target list.
    for model in ("standard", "structured"):
        selected = [r for r in data if r["phase"] == "holdout" and r["profile"] == model]
        for metric in ("cls2", "cls8"):
            mean = variance = 0
            for fgk, weight in ((True, 598 / 719), (False, 121 / 719)):
                values = [r[metric] for r in selected if (r["star"] >= 0.6) == fgk]
                mean += weight * stats.mean(values)
                variance += weight**2 * stats.variance(values) / len(values)
            print(
                "Projected",
                model,
                metric,
                "per 100",
                round(100 * mean, 2),
                "SE",
                round(100 * math.sqrt(variance), 2),
            )


def interiors(paths):
    panels = {"standard": {}, "evolution": {}}
    for path in paths:
        with path.open() as f:
            for line in f:
                j = json.loads(line)
                job = j["job"]
                if job["phase"] != "compare" or job["profile"] not in panels:
                    continue
                for snapshot in j["results"]:
                    for body, extra in zip(snapshot["planets"], snapshot["inventory"], strict=True):
                        panels[job["profile"]][job["seed"], body[0]] = (body[1], body[2], extra[3])
    base, variant = panels.values()
    changes = [
        abs(variant[k][1] / base[k][1] - 1)
        for k in base.keys() & variant.keys()
        if min(base[k][0], variant[k][0]) >= 0.12
    ]
    print(
        "Matched",
        len(changes),
        "radius changes above 1% and 5%",
        sum(c > 0.01 for c in changes),
        sum(c > 0.05 for c in changes),
    )
    for profile, matching in panels.items():
        print("Surviving branch XUV", profile, sum(v[2] for v in matching.values()))


def summary(data):
    groups = defaultdict(dict)
    for r in data:
        group = "M" if r["star"] < 0.6 else "FGK"
        groups[r["phase"], group, r["profile"]][r["seed"]] = r
    for (phase, group, model), by_seed in sorted(groups.items()):
        rs = list(by_seed.values())
        print(
            phase,
            group,
            model,
            len(rs),
            "planets",
            sum(r["n"] for r in rs),
            "close",
            sum(r["close"] for r in rs),
        )
        tests = {
            "pair": lambda r: r["close"] >= 2,
            "small": lambda r: r["small"] > 0,
            "five": lambda r: r["compact"] > 0,
            "wide": lambda r: r["wide"] > 0,
            "earth": lambda r: r["earth"] > 0,
            "solar": lambda r: r["solar"],
            "eight": lambda r: r["eight"],
            "giant": lambda r: r["giants"] > 0,
            "hot": lambda r: r["hot"] > 0,
            "post": lambda r: r["post"] != "",
        }
        for label, hit in tests.items():
            k = sum(hit(r) for r in rs)
            print(
                label, k, "95% Wilson", *(round(100 * v, 2) for v in wilson(k, len(rs))), end="  "
            )
            if phase in ("holdout", "compare") and model != "standard":
                control = groups[phase, group, "standard"]
                diff = [int(hit(r)) - int(hit(control[i])) for i, r in by_seed.items()]
                print(
                    "gained",
                    diff.count(1),
                    "lost",
                    diff.count(-1),
                    "pp",
                    round(100 * stats.mean(diff), 2),
                    "SE",
                    round(100 * stats.stdev(diff) / math.sqrt(len(diff)), 2),
                    end="  ",
                )
            print()
        if phase in ("screen", "holdout"):
            solar = [r for r in rs if 0.9 <= r["star"] <= 1.1]
            if solar:
                print(
                    "Solar mass hosts",
                    len(solar),
                    "broad analogues",
                    sum(r["solar"] for r in solar),
                    "eight",
                    sum(r["eight"] for r in solar),
                    "with candidate",
                    sum(r["solar_earth"] for r in solar),
                )
            print(
                "Earth candidates",
                sum(r["earth"] for r in rs),
                "non-overlapping hosts",
                sum(r["separated"] > 0 for r in rs),
                "dry hosts",
                sum(r["dry"] > 0 for r in rs),
            )
        if phase == "screen":
            # Rank before the local temperature-dependent ice enhancement.
            ranked = sorted(rs, key=lambda r: r["z"] * r["disk"] * r["star"] ** 1.2)
            size = len(ranked) // 4
            assert 4 * size == len(ranked)
            for offset in range(0, len(ranked), size):
                part = ranked[offset : offset + size]
                print(
                    "Base solid supply quartile",
                    offset // size + 1,
                    "size",
                    len(part),
                    "outer >=10",
                    sum(r["max_outer"] >= 10 for r in part),
                    "wide",
                    sum(r["wide"] > 0 for r in part),
                )
            for high in (False, True):
                split = [r for r in rs if (r["z"] >= 1) == high]
                print(
                    "metallicity >= solar",
                    high,
                    len(split),
                    "outer >=10",
                    sum(r["max_outer"] >= 10 for r in split),
                    "at least one counted planet",
                    sum(r["n"] > 0 for r in split),
                )
        print(
            "Projected giants per hundred",
            *[round(100 * stats.mean(r[k] for r in rs), 2) for k in ("cls2", "cls8")],
        )


if __name__ == "__main__":
    if sys.argv[1:] == ["--plan"]:
        print(json.dumps(list(plan())))
    else:
        paths = [Path(p) for p in sys.argv[1:]]
        data = measure(paths)
        inventory(paths, data)
        export(data, "frontiers", replay)
        summary(data)
        interiors(paths)
        projection(data)
        retention(data)
