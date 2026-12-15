"""Measure matched formation and survival runs with the same cuts as the census."""

import csv
import itertools
import json
import math
import statistics
import sys
from collections import defaultdict
from urllib.parse import urlencode

from census_report import DATA, Body, export, fingerprint, measure, temperature, wilson

# Use the actual central mass and both planets' masses. This is a spacing
# diagnostic. Neither a large spacing nor non-overlap proves long-term stability.
EARTH_SOLAR = 3.0034896e-6


def spacing(left, right, star):
    radius = (
        (left.axis + right.axis) / 2 * ((left.mass + right.mass) * EARTH_SOLAR / (3 * star)) ** (1 / 3)
    )
    return (right.axis - left.axis) / radius


def metrics(bodies, star):
    planets = [p for p in bodies if p.mass >= 0.12]
    pairs = list(itertools.pairwise(planets))
    short = [p for p in bodies if p.period(star) < 50]
    compact = [p for p in short if 1 <= p.radius <= 4.5]
    wide = [p for p in planets if 8 <= p.axis < 32 and 30 <= p.mass <= 6000]
    return {
        "short": len(short),
        "tiny": sum(p.radius < 1 for p in short),
        "close": len(compact),
        "small": sum(p.period(star) >= 5 and p.radius <= 2 for p in compact),
        "wide": len(wide),
        "max_outer": max((p.mass for p in bodies if 8 <= p.axis < 32), default=0),
        "min_hill": min((spacing(l, r, star) for l, r in pairs), default=""),
        "overlap": sum(l.axis * (1 + l.ecc) >= r.axis * (1 - r.ecc) for l, r in pairs),
    }


def rows(paths):
    # A longer continuation may repeat early checkpoints. Require identical
    # measurements before merging. Never count a replay as a second star.
    seen = {}
    for path in paths:
        with open(path) as f:
            for line in f:
                d = json.loads(line)
                j, c = d["job"], d["config"]
                profile = j.get("profile", "standard")
                assert c.get("profile", "standard") == profile and j["seed"] == c["seed"]
                assert c["scenario"] == "discovery"
                star = c["star_mass_solar"]
                for s in d["results"]:
                    ps = [Body(*v) for v in s["planets"]]
                    assert ps == sorted(ps, key=lambda p: p.axis)
                    assert all(
                        0 <= p.ecc < 1 and 0 < p.mass and p.axis > 0 and p.radius > 0 for p in ps
                    )
                    assert s.get("residual", 0) < 1e-6
                    r = dict(
                        phase=j["phase"],
                        profile=profile,
                        level=j.get("refinement", 0),
                        seed=c["seed"],
                        age=s["age"],
                        star=star,
                        disk=c["disk_mass_mmsn"],
                        z=c["metallicity"],
                        alpha=c["alpha_visc"],
                        lifetime=c["disk_lifetime_myr"],
                        migration=c["migration_strength"],
                        actual=s["actual"],
                        years=s["years"],
                        post=s["post"] if s["post"] is not None else "",
                        gas=s["gas"],
                        hz_in=s["hz"][0],
                        hz_out=s["hz"][1],
                        impacts=s["impacts"],
                        hits=s["hits"],
                        ejected=s["ejected"],
                        eaten=s["eaten"],
                        mergers=s["mergers"],
                        **measure(ps, star, s["hz"]),
                        **metrics(ps, star),
                        sha256=fingerprint(s, ps),
                        bodies=ps,
                    )
                    key = tuple(r[k] for k in ("phase", "profile", "level", "seed", "age"))
                    if key in seen and seen[key] != r:
                        raise ValueError(f"Different results for {key}")
                    seen[key] = r
    return [seen[k] for k in sorted(seen)]


def plan():
    jobs = {}
    with (DATA / "growth.csv").open() as f:
        for r in csv.DictReader(f):
            key = r["phase"], r["profile"], int(r["level"]), int(r["seed"])
            job = jobs.setdefault(
                key,
                {
                    "scenario": "discovery",
                    "phase": key[0],
                    "profile": key[1],
                    "refinement": key[2],
                    "seed": key[3],
                    "ages": [],
                },
            )
            job["ages"].append(float(r["age"]))
    print(json.dumps(list(jobs.values())))


def link(r):
    if r["level"]:
        return ""  # Timestep convergence is a numerical control only.
    params = {"scenario": "discovery", "seed": r["seed"], "age": r["age"], "view": "analysis"}
    if r["profile"] != "standard":
        params["model"] = r["profile"]
    return "https://accreto.tre.systems/?" + urlencode(params)


def tracks(data):
    """Small standalone extract so the diagram need not fetch the full body catalogue."""
    samples = defaultdict(dict)
    for r in data:
        if r["phase"] == "wide" and r["age"] >= 5.55:
            samples[r["seed"]][r["age"]] = [
                [p.id, p.axis, p.mass] for p in r["bodies"] if 30 <= p.mass <= 6000
            ]
    if not samples:
        return
    ages = sorted(next(iter(samples.values())))
    systems = []
    for seed, snapshots in sorted(samples.items()):
        (original,) = [i for i, a, _ in snapshots[5.55] if 8 <= a < 32]
        frames = [snapshots[age] for age in ages]
        assert all(0 < a < 16 for frame in frames for _, a, _ in frame)
        assert all(any(i == original for i, _, _ in frame) for frame in frames)
        systems.append({"seed": seed, "original": original, "frames": frames})
    with open("growth-tracks.json", "w") as f:
        json.dump({"ages": ages, "systems": systems}, f, separators=(",", ":"))
        f.write("\n")


def paired_census(data):
    """Reuse the reference M stars and change only the matched FGK disks."""
    with (DATA / "census.csv").open() as f:
        stars = [r for r in csv.DictReader(f) if r["phase"] == "holdout" and float(r["age"]) == 5.55]
    fgk = {int(r["seed"]): r for r in stars if float(r["star"]) >= 0.6}
    md = [r for r in stars if float(r["star"]) < 0.6]
    rings = [
        r
        for r in data
        if r["phase"] in ("cores", "dust", "extent") and r["profile"] == "ring" and r["age"] == 5.55
    ]
    if len(rings) != len(fgk):
        print("Partial ring sample", len(rings), "of", len(fgk))
        return
    assert {r["seed"] for r in rings} == fgk.keys()
    baseline = [fgk[r["seed"]] for r in rings]
    for a, b in zip(baseline, rings):
        assert all(float(a[x]) == b[x] for x in ("star", "disk", "alpha", "lifetime", "z", "migration"))
    for k in ("earth", "hot", "cls8"):
        a, b = ({int(r["seed"]) for r in rs if float(r[k]) > 0} for rs in (baseline, rings))
        print(k, "FGK hosts", len(a), len(b), "gains", len(b - a), "losses", len(a - b))
    weight = 598 / 719
    for k in ("cls2", "cls8"):
        controls = [float(r[k]) for r in baseline]
        trial = [r[k] for r in rings]
        low = [float(r[k]) for r in md]
        for label, xs in [("standard", controls), ("ring", trial)]:
            rate = weight * statistics.mean(xs) + (1 - weight) * statistics.mean(low)
            se = math.hypot(
                weight * statistics.stdev(xs) / math.sqrt(len(xs)),
                (1 - weight) * statistics.stdev(low) / math.sqrt(len(low)),
            )
            print(k, label, f"{100 * rate:.2f} ± {100 * se:.2f}")
        dx = [100 * weight * (b - a) for a, b in zip(controls, trial)]
        print(
            "Paired difference",
            f"{statistics.mean(dx):.2f} ± {statistics.stdev(dx) / math.sqrt(len(dx)):.2f}",
        )


def ring_retention(data):
    """Count the same bodies again, keeping other late arrivals separate."""
    sample = {
        (r["seed"], r["age"]): r
        for r in data
        if r["phase"] in ("dust", "cores", "extent") and r["profile"] == "ring"
    }

    def giants(r):
        return {b.id for b in r["bodies"] if 8 <= b.axis < 32 and 30 <= b.mass <= 6000}

    original = {i: giants(r) for (i, a), r in sample.items() if a == 5.55 and r["wide"]}
    for age in (11.1, 22.2):
        selected = [i for i in original if (i, age) in sample]
        result = []
        for i in selected:
            r = sample[i, age]
            bound = {p.id for p in r["bodies"]}
            now = giants(r)
            result.append(
                (
                    len(original[i]),
                    len(original[i] & bound),
                    len(original[i] & now),
                    len(now - original[i]),
                    int(bool(now)),
                    int(bool(now & original[i])),
                    int(r["post"] != ""),
                )
            )
        print(
            "Ring follow-up",
            age,
            len(selected),
            "hosts. Original, bound, retained, arrivals, hosts, retaining hosts, gas off",
            *[sum(col) for col in zip(*result)],
        )


def follow_up(data):
    long = defaultdict(dict)
    ids = {}
    for r in data:
        seed, age = r["seed"], r["age"]
        if r["phase"] == "long":
            long[age][seed] = r
        if r["phase"] == "wide" and age == 5.55:
            (ids[seed],) = [p.id for p in r["bodies"] if 8 <= p.axis < 32 and 30 <= p.mass <= 6000]
    for age, rs in sorted(long.items()):
        sample = list(rs.values())
        gaps = [r["min_hill"] for r in sample if r["min_hill"] != ""]
        years = [r["years"] for r in sample]
        print(
            "Long",
            age,
            len(rs),
            "orbital years",
            round(min(years)),
            round(max(years)),
            "systems with spacing",
            len(gaps),
            "median",
            round(statistics.median(gaps), 2) if gaps else "–",
            *(f"{x}={sum(r[x] > 0 for r in sample)}" for x in ("earth", "overlap", "hits", "ejected")),
            "gas gone",
            sum(r["post"] != "" for r in sample),
        )
    if 55.5 in long and 22.2 in long:
        extra = [r["impacts"] - long[22.2][i]["impacts"] for i, r in long[55.5].items()]
        print("After 22.2", sum(extra), "impacts in", sum(x > 0 for x in extra), "systems")
        for overlap in (False, True):
            stars = [i for i, r in long[22.2].items() if (r["overlap"] > 0) == overlap]
            events = sum(long[55.5][i]["impacts"] > long[22.2][i]["impacts"] for i in stars)
            print("Overlap", overlap, "later impact", events, "of", len(stars))
    for r in data:
        if r["age"] < 5.55:
            continue
        if r["phase"] in ("wide", "fine") and r["seed"] in ids and r["age"] in (5.55, 22.2, 55.5):
            i = ids[r["seed"]]
            axes = [round(p.axis, 3) for p in r["bodies"] if p.id == i]
            print("Tracked", r["seed"], r["level"], r["age"], i, axes, "wide", r["wide"])
        if (
            r["profile"] == "free"
            and r["phase"] in ("drift", "fine")
            and (r["close"] >= 2 or r["age"] > 5.55 or r["level"])
        ):
            bodies = [p.id for p in r["bodies"] if p.period(r["star"]) < 50 and 1 <= p.radius <= 4.5]
            print("Compact", r["seed"], r["level"], r["age"], bodies, "impacts", r["impacts"])


def summarize(data):
    groups = defaultdict(list)
    for r in data:
        g = r["phase"], r["profile"], r["age"], "M" if r["star"] < 0.6 else "FGK"
        groups[g].append(r)
    for (phase, profile, age, g), rs in sorted(groups.items()):
        if (
            age != 5.55
            and phase not in ("wide", "long", "fine")
            and not (phase == "drift" and age > 5.55)
        ):
            continue
        k = sum(r["close"] >= 2 for r in rs)
        ci = wilson(k, len(rs))
        print(phase, profile, age, g, len(rs), "pairs", k, "95%", *(round(v * 100, 1) for v in ci))
        print(
            " ".join(
                f"{x}={sum(r[x] for r in rs):.2f}"
                for x in ("short", "tiny", "close", "small", "wide", "cls2", "cls8", "hot", "hits")
            )
        )
        print(
            "hosts",
            *(f"{x}={sum(r[x] > 0 for r in rs)}" for x in ("wide", "hot", "earth", "overlap", "hits")),
            "3+",
            sum(r["close"] >= 3 for r in rs),
            "5+",
            sum(r["close"] >= 5 for r in rs),
        )
        if phase == "check":
            ts = [r for r in rs if 4100 <= temperature(r) <= 6100]
            print(
                "4100–6100 K",
                len(ts),
                "5–50 d",
                sum(r["small"] > 0 for r in ts),
                "hosts",
                sum(r["small"] for r in ts),
                "planets",
            )
            controls = {r["seed"]: r for r in groups["check", "standard", age, g]}
            for x in ("cls2", "cls8", "hot"):
                diffs = [100 * (r[x] - controls[r["seed"]][x]) for r in rs]
                print(
                    x,
                    "per 100, paired difference",
                    round(statistics.mean(diffs), 2),
                    "±",
                    round(statistics.stdev(diffs) / math.sqrt(len(diffs)), 2),
                )


if __name__ == "__main__":
    if sys.argv[1:] == ["--plan"]:
        plan()
    else:
        data = rows(sys.argv[1:])
        summarize(data)
        paired_census(data)
        follow_up(data)
        ring_retention(data)
        export(data, "growth", link)
        tracks(data)
