"""Pair disk models at fixed seeds, with separate numerical controls after dispersal."""

import csv
import json
import math
import statistics as stats
import sys
from collections import Counter, defaultdict
from pathlib import Path

from census_report import DATA, export, wilson
from growth_report import link, rows


def plan():
    with (DATA / "frontiers.csv").open() as f:
        catalog = list(csv.DictReader(f))
    # Two small panels for exploring parameters. Only the first conditions
    # on early wide-giant formation in Standard.
    for phase, source in (("outer", "screen"), ("pilot", "holdout")):
        seeds = sorted(
            {
                int(r["seed"])
                for r in catalog
                if r["phase"] == source
                and r["profile"] == "standard"
                and float(r["star"]) >= 0.6
                and (phase != "outer" or int(r["wide"]))
            }
        )[:16]
        yield from disks(
            phase, seeds, "standard structured inertia faint-rings partial moderate moderate-drift"
        )
    # Discovery assigns every third index to an M star.
    seeds = [i for i in range(230_000_000, 230_000_180) if i % 3 != 2]
    yield from disks("validation", seeds, "standard structured partial moderate moderate-drift")
    for r in json.loads((DATA / "stability-states.json").read_text()):
        c = r["cutoff"]
        for fine in [False, True]:
            yield {
                "phase": "fine" if fine else "normal",
                "fine": fine,
                "scenario": "discovery",
                "profile": c["profile"],
                "seed": int(c["seed"]),
                "pebbles": True,
                "ages": [round(c["age_myr"] + 0.4625, 8)],
            }


def disks(phase, seeds, models):
    for seed in seeds:
        for profile in models.split():
            job = {
                "phase": phase,
                "scenario": "discovery",
                "seed": seed,
                "profile": profile,
                "pebbles": True,
                "ages": [1.85, 5.55],
            }
            yield job
            if profile == "moderate-drift":
                yield {**job, "phase": "slow-" + phase, "migration": 0.3}


def replay(r):
    suffix = "&fine=1" if r["phase"] == "fine" else ""
    if r["phase"].startswith("slow-"):
        suffix += "&mig=0.3"
    return link(r) + suffix


def key(job, age):
    return job["phase"], job["profile"], job["seed"], age


def measure(paths):
    expected = {key(j, age) for j in plan() for age in j["ages"]}
    bands = {}
    for path in paths:
        with open(path) as f:
            for line in f:
                record = json.loads(line)
                job, cfg = record["job"], record["config"]
                assert cfg.get("fine_orbits", False) == (job["phase"] == "fine")
                for s in record["results"]:
                    k = key(job, s["age"])
                    assert k in expected and k not in bands
                    bands[k] = s["pebbles"]
                    assert all(math.isfinite(v) and v >= 0 for v in bands[k])
    assert expected == bands.keys(), f"{len(expected - bands.keys())} missing checkpoints"
    data = rows(paths)
    for r in data:
        r["pebbles_2_8_me"], r["pebbles_8_32_me"] = bands[key(r, r["age"])]
        r["mid"] = sum(2 <= b.axis < 8 and 30 <= b.mass <= 6000 for b in r["bodies"])
        if r["phase"] in ("fine", "normal"):
            assert math.isclose(r["post"], 26)
        else:
            assert r["star"] >= 0.6
            assert r["migration"] == (0.3 if r["phase"].startswith("slow-") else 0.5)
    return data


def tracks(early, late):
    # Track the same body ID only within a run. An ID absent from the
    # catalogue can also be below threshold or absorbed in a merger.
    counts = Counter()
    for first, last in zip(early, late, strict=True):
        assert first["seed"] == last["seed"]
        final = {p.id: p for p in last["bodies"]}
        for p in first["bodies"]:
            if not (8 <= p.axis < 32 and 30 <= p.mass <= 6000):
                continue
            if p.id not in final:
                counts["absent"] += 1
                continue
            q = final[p.id]
            if not 30 <= q.mass <= 6000:
                counts["other mass"] += 1
            else:
                counts["inside" if q.axis < 8 else "wide" if q.axis < 32 else "outside"] += 1
    return dict(counts)


def inward(early, late):
    """Find the early orbit of each final close planet where the ID is visible."""
    counts = Counter()
    for first, last in zip(early, late, strict=True):
        assert first["seed"] == last["seed"]
        initial = {p.id: p for p in first["bodies"]}
        for p in last["bodies"]:
            if 1 <= p.radius <= 4.5 and p.period(last["star"]) < 50:
                if p.id not in initial:
                    counts["absent"] += 1
                elif initial[p.id].period(first["star"]) < 50:
                    counts["already short"] += 1
                else:
                    counts["crossed 50 days"] += 1
    return dict(counts)


def chart(groups):
    points = []
    for model, strength in [
        ("standard", 0.5),
        ("partial", 0.5),
        ("moderate", 0.5),
        ("structured", 0.5),
        ("moderate-drift", 0.5),
        ("moderate-drift", 0.3),
    ]:
        early, late = (groups["validation", model, strength, age] for age in (1.85, 5.55))
        assert len(early) == len(late) == 120

        def giants(panel):
            return [sum(r[key] > 0 for r in panel) for key in ("mid", "wide")]

        points.append(
            {
                "model": model,
                "strength": strength,
                "pebbles": [
                    stats.median(r[key] for r in early)
                    for key in ("pebbles_2_8_me", "pebbles_8_32_me")
                ],
                "early": giants(early),
                "late": giants(late),
                "inner": [sum(r["close"] >= 2 for r in late), sum(r["hot"] > 0 for r in late)],
            }
        )
    Path("balance-chart.json").write_text(json.dumps(points, separators=(",", ":")) + "\n")


def matched_probability(gains, losses):
    """Exact two-sided McNemar test conditional on discordant host counts."""
    n = gains + losses
    tail = sum(math.comb(n, k) for k in range(min(gains, losses) + 1))
    return min(1.0, 2 * tail / 2**n)


def summary(data):
    groups = defaultdict(list)
    for r in data:
        if r["phase"] not in ("fine", "normal"):
            groups[r["phase"].removeprefix("slow-"), r["profile"], r["migration"], r["age"]].append(
                r
            )
    chart(groups)
    for (phase, profile, migration, age), late in sorted(groups.items()):
        if age != 5.55:
            continue
        early = groups[phase, profile, migration, 1.85]
        ref = groups[phase, "standard", 0.5, age]
        assert [r["seed"] for r in ref] == [r["seed"] for r in late]
        pebbles = [
            round(stats.median(r[k] for r in early), 2)
            for k in ("pebbles_2_8_me", "pebbles_8_32_me")
        ]
        print(
            phase,
            profile,
            migration,
            len(late),
            "pebbles",
            pebbles,
            "early giants",
            tracks(early, late),
            "close planets",
            inward(early, late),
        )
        for metric in ("mid", "wide", "close", "hot", "earth", "overlap"):
            threshold = 2 if metric == "close" else 1

            def present(r, metric=metric, threshold=threshold):
                return r[metric] >= threshold if metric != "hot" else r["hot"] > 0

            hosts = sum(map(present, late))
            change = Counter(
                int(present(r)) - int(present(s)) for r, s in zip(late, ref, strict=True)
            )
            lo, hi = wilson(hosts, len(late))
            prob = matched_probability(change[1], change[-1])
            print(
                f" {metric} {hosts} (+{change[1]}/-{change[-1]}, {100 * lo:.1f}–{100 * hi:.1f}%, p={prob:.3g})",
                end="",
            )
        print()
        if phase == "validation":
            for metric in ("cls2", "cls8"):
                values = [100 * r[metric] for r in late]
                print(
                    f" {metric} {stats.mean(values):.2f} ± {stats.stdev(values) / math.sqrt(len(values)):.2f}",
                    end="",
                )
            print()

    fast, slow = (groups["validation", "moderate-drift", m, 5.55] for m in (0.5, 0.3))
    for k, threshold in [("hot", 0), ("close", 1), ("wide", 0)]:
        a, b = ({r["seed"] for r in rs if r[k] > threshold} for rs in (fast, slow))
        print(
            "Slower corotation",
            k,
            len(b - a),
            len(a - b),
            matched_probability(len(b - a), len(a - b)),
        )


if __name__ == "__main__":
    if sys.argv[1:] == ["--plan"]:
        print(json.dumps(list(plan())))
    else:
        data = measure([Path(p) for p in sys.argv[1:]])
        summary(data)
        export(data, "balance", replay)
