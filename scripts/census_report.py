"""Measure the /census experiment, or make a replay plan from its published inputs."""

import csv
import hashlib
import json
import math
import statistics
import struct
import sys
from collections import defaultdict
from pathlib import Path
from typing import NamedTuple
from urllib.parse import urlencode

DATA = Path("static/data")
MJ = 317.828
OVERRIDES = {"pilot", "control", "trial", "trial-check"}
with (DATA / "solar-reference.csv").open() as f:
    SOLAR = [(float(r["axis_au"]), float(r["mass_1e24kg"]) / 5.97217) for r in csv.DictReader(f)]


class Body(NamedTuple):
    id: int
    mass: float
    radius: float
    axis: float
    ecc: float
    water: float
    gas: float
    kind: str
    hz: bool
    full: bool

    def period(self, star):
        return 365.25 * math.sqrt(self.axis**3 / (star + 3.0034896e-6 * self.mass))

    def earth(self):
        return (
            self.full
            and 0.5 <= self.mass <= 2
            and 0.8 <= self.radius <= 1.25
            and self.gas < 1
            and self.water < 10
        )


def projection(mass, limit):
    """P(m sin i >= limit) for isotropic viewing directions."""
    return math.sqrt(max(0.0, 1 - (limit / mass) ** 2))


def projected_host(masses, low, high=math.inf):
    # For a common disk inclination the acceptable cos(i) intervals can overlap.
    end = total = 0.0
    for a, b in sorted((projection(m, high), projection(m, low)) for m in masses):
        total += max(0.0, b - max(a, end))
        end = max(end, b)
    return total


def eight_match(bodies):
    # The chart is ordered by axis. Take the first unused hit for each reference orbit.
    remaining = iter(bodies)
    return all(
        any(
            0.75 * a <= b.axis <= 1.25 * a and 0.5 * m <= b.mass <= 2 * m and b.ecc < 0.25
            for b in remaining
        )
        for a, m in SOLAR
    )


def measure(bodies, star, hz):
    inner, outer = hz
    planets = [b for b in bodies if b.mass >= 0.12]

    def cls(lo, hi):
        return sum(
            projection(b.mass, 30) - projection(b.mass, 6000) for b in planets if lo <= b.axis < hi
        )

    def small(r_min, r_max, days):
        return sum(r_min <= b.radius <= r_max and b.period(star) < days for b in bodies)

    jup = [b.mass for b in planets if 3 <= b.axis < 7 and b.ecc < 0.3]
    hot = [b.mass for b in planets if b.period(star) < 10]
    sizes = [b for b in bodies if 0.5 <= b.radius <= 1.5 and inner <= b.axis <= outer]
    earths = [b for b in sizes if b.earth()]

    def separated(b):
        # Disjoint radial ranges are a conservative geometric screen only.
        return all(
            other.id == b.id
            or other.axis * (1 - other.ecc) > b.axis * (1 + b.ecc)
            or other.axis * (1 + other.ecc) < b.axis * (1 - b.ecc)
            for other in planets
        )

    sun = 0.9 <= star <= 1.1
    rocky = [b for b in planets if 0.3 <= b.axis < 2 and b.mass <= 2.5 and b.gas < 1]
    cold = any(3 <= b.axis < 7 and b.ecc < 0.2 and 0.3 * MJ <= b.mass <= 3 * MJ for b in planets)
    analog = sun and cold and len(rocky) >= 2 and not any(b.mass > 5 and b.axis < 2 for b in planets)
    return {
        "n": len(planets),
        "giants": sum(b.kind == "gas-giant" for b in planets),
        "cls2": cls(2, 8),
        "cls8": cls(8, 32),
        "hot": projected_host(hot, 0.1 * MJ),
        "jupiter": projected_host(jup, 0.3 * MJ, 13 * MJ),
        "kepler": int(small(1, 20, 400) > 0),
        "m200": small(1, 4, 200),
        "compact": int(small(1, 4.5, 50) >= 5),
        "trio": int(small(0.6, 1.6, 25) >= 3),
        "pair": int(sum(b.mass >= 0.3 * MJ and b.period(star) < 100 for b in planets) >= 2),
        "seven": int(small(0.7, 1.3, 20) >= 7),
        "hz_size": len(sizes),
        "hz_full": sum(b.full for b in sizes),
        "earth": len(earths),
        "dry": sum(b.gas < 0.1 and b.water < 1 for b in earths),
        "separated": sum(separated(b) for b in earths),
        "mixed": int(bool(rocky) and any(2 <= b.axis < 12 and b.mass >= 30 for b in planets)),
        "solar": int(analog),
        "solar_earth": int(analog and bool(earths)),
        "small_inner": int(analog and not any(b.axis < 2 and b.radius > 2 for b in planets)),
        "eight": int(sun and eight_match(bodies)),
    }


def fingerprint(s, bodies):
    values = [s["actual"], s["years"], s["gas"], *s["hz"], s["impacts"]]
    for b in bodies:
        values.extend((*b[:7], b.hz, b.full))
    return hashlib.sha256(struct.pack(f"<{len(values)}d", *values)).hexdigest()


def rows(paths):
    for path in paths:
        with open(path) as f:
            for line in f:
                entry = json.loads(line)
                job, c = entry["job"], entry["config"]
                assert c["physics_version"] == "2"
                phase = job.get("phase", "pilot")
                for s in entry["results"]:
                    if phase == "pilot" and s["age"] != 5.55:
                        continue
                    bodies = [Body(*v) for v in s["planets"]]
                    if phase == "pilot":
                        bodies = [b for b in bodies if b.mass >= 0.12]
                    assert all(
                        b.axis > 0
                        and b.mass > 0
                        and b.radius > 0
                        and 0 <= b.ecc < 1
                        and 0 <= b.water <= 100
                        and 0 <= b.gas <= 100
                        for b in bodies
                    )
                    star = c["star_mass_solar"]
                    assert star > 0 and 0 < s["hz"][0] < s["hz"][1]
                    yield dict(
                        phase=phase,
                        scenario=c["scenario"],
                        seed=c["seed"],
                        age=s["age"],
                        disk=c["disk_mass_mmsn"],
                        migration=c["migration_strength"],
                        scale=job.get("scale", 0.85) if phase == "pilot" else "",
                        star=star,
                        z=c["metallicity"],
                        lifetime=c["disk_lifetime_myr"],
                        alpha=c["alpha_visc"],
                        actual=s["actual"],
                        years=s["years"],
                        gas=s["gas"],
                        impacts=s["impacts"],
                        hz_in=s["hz"][0],
                        hz_out=s["hz"][1],
                        **measure(bodies, star, s["hz"]),
                        sha256=fingerprint(s, bodies),
                        bodies=bodies,
                    )


def replay_url(r):
    params = {k: r[k] for k in ("scenario", "seed", "age")}
    if r["phase"] in OVERRIDES:
        params.update(d=r["disk"], mig=r["migration"])
    return "https://accreto.tre.systems/?" + urlencode(params) + "&view=analysis"


def plan():
    runs = {}
    with (DATA / "census.csv").open() as f:
        for r in csv.DictReader(f):
            key = r["phase"], r["seed"], r["disk"], r["migration"], r["scale"]
            job = runs.setdefault(
                key,
                {"scenario": r["scenario"], "seed": int(r["seed"]), "phase": r["phase"], "ages": []},
            )
            job["ages"].append(float(r["age"]))
            if r["phase"] in OVERRIDES:
                job.update(disk=float(r["disk"]), migration=float(r["migration"]))
            if r["phase"] == "pilot":
                job.update(scale=float(r["scale"]))
    print(json.dumps(list(runs.values())))


def wilson(k, n):
    z = 1.95996398454
    p = k / n
    d = z * math.sqrt(p * (1 - p) / n + z * z / (4 * n * n))
    return tuple(
        max(0.0, min(1.0, (p + z * z / (2 * n) + sign * d) / (1 + z * z / n))) for sign in (-1, 1)
    )


def temperature(r):
    return 5778 * r["star"] ** 0.505  # Used only to select FGK hosts.


def summary(data):
    groups = defaultdict(list)
    for r in data:
        group = r["phase"], r["age"]
        if r["phase"] == "trial":
            group += (r["disk"], r["migration"])
        if r["phase"] == "pilot":
            groups[("pilot", r["scale"], r["migration"])].append(r)
        else:
            groups[group].append(r)
    for group, sample in sorted(groups.items()):
        print(group, len(sample))
        for key in ("cls2", "cls8", "hot", "jupiter", "hz_size", "m200", "kepler"):
            x = [r[key] for r in sample]
            print(f"{key} {statistics.mean(x):.4f}", end="  ")
        print()
        if group[0] == "pilot":
            continue
        for key in (
            "hz_size",
            "hz_full",
            "earth",
            "dry",
            "separated",
            "mixed",
            "solar",
            "solar_earth",
            "small_inner",
            "eight",
        ):
            n = len(sample)
            k = sum(r[key] > 0 for r in sample)
            lo, hi = wilson(k, n)
            print(f"{key} {k} ({100 * k / n:.1f}%, {100 * lo:.1f}–{100 * hi:.1f})", end="  ")
        print()
        print(
            "Gas below torque cutoff",
            sum(r["gas"] < 0.003 for r in sample),
            "Unprojected hot hosts",
            sum(r["hot"] > 0 for r in sample),
            "Earth-like planets",
            sum(r["earth"] for r in sample),
        )
        if group[0] != "holdout":
            continue
        fg = [r for r in sample if r["star"] >= 0.6]
        md = [r for r in sample if r["star"] < 0.6]
        short = [[b.radius for b in r["bodies"] if b.period(r["star"]) < 50] for r in fg]
        sizes = [radius for host in short for radius in host]
        print(
            "FGK under 50 days",
            len(sizes),
            "below 1 R_E",
            sum(r < 1 for r in sizes),
            "above 4.5 R_E",
            sum(r > 4.5 for r in sizes),
            "2+ bodies",
            sum(len(host) >= 2 for host in short),
            "3+ bodies",
            sum(len(host) >= 3 for host in short),
        )
        for key in ("cls2", "cls8"):
            grids = [(598 / 719, [r[key] for r in fg]), (121 / 719, [r[key] for r in md])]
            if all(len(x) > 1 for _, x in grids):
                rate = sum(w * statistics.mean(x) for w, x in grids)
                se = math.sqrt(sum(w * w * statistics.variance(x) / len(x) for w, x in grids))
                print(f"CLS {key} {100 * rate:.2f} ± {100 * se:.2f}")
        for key, sample2 in (
            ("FGK", fg),
            ("M", md),
            ("sun", [r for r in fg if 0.9 <= r["star"] <= 1.1]),
            ("Bryson", [r for r in fg if 4800 <= temperature(r) <= 6300]),
            ("Zhu", [r for r in fg if 4700 <= temperature(r) <= 6500]),
        ):
            if not sample2:
                continue
            print(
                key,
                len(sample2),
                "sums",
                " ".join(
                    f"{k}={sum(r[k] for r in sample2):.3f}"
                    for k in (
                        "hot",
                        "jupiter",
                        "m200",
                        "kepler",
                        "compact",
                        "pair",
                        "trio",
                        "seven",
                        "hz_size",
                        "earth",
                        "solar",
                        "solar_earth",
                        "mixed",
                    )
                ),
            )


def paired(data):
    for age in (5.55, 11.1):
        controls, tests = [
            {r["seed"]: r for r in data if r["age"] == age and r["phase"] == phase}
            for phase in ("control", "holdout")
        ]
        if not controls or not controls.keys() <= tests.keys():
            continue
        for seed, c in controls.items():
            t = tests[seed]
            assert all(c[k] == t[k] for k in ("star", "z", "lifetime", "alpha"))
            assert t["migration"] == 0.5 and t["disk"] == max(0.3, c["disk"] * 0.45 / 0.85)
        print("Matched FGK", age, len(controls))
        for key in ("hot", "jupiter", "cls2", "cls8", "earth", "kepler"):

            def values(group, key=key, controls=controls):
                return [
                    100 * (int(group[i][key] > 0) if key == "earth" else group[i][key])
                    for i in controls
                ]

            a, b = values(controls), values(tests)
            delta = [v - u for u, v in zip(a, b)]
            print(
                f"{key} {statistics.mean(a):.2f} → {statistics.mean(b):.2f}, "
                f"{statistics.mean(delta):+.2f} ± {statistics.stdev(delta) / math.sqrt(len(a)):.2f}"
            )


def export(data, name="census", replay=replay_url):
    keys = [k for k in data[0] if k != "bodies"]
    with open(f"{name}.csv", "w", newline="") as f, open(f"{name}-bodies.csv", "w", newline="") as g:
        systems = csv.DictWriter(f, fieldnames=["row", *keys, "replay"], lineterminator="\n")
        systems.writeheader()
        bodies = csv.writer(g, lineterminator="\n")
        bodies.writerow(
            [
                "row",
                "id",
                "mass_me",
                "radius_re",
                "axis_au",
                "eccentricity",
                "water_pct",
                "gas_pct",
                "kind",
                "hz",
                "whole_hz",
            ]
        )
        for i, row in enumerate(data, 1):
            url = replay(row)
            systems.writerow({"row": i, **{k: row[k] for k in keys}, "replay": url and url + "&physics=2"})
            for b in row["bodies"]:
                bodies.writerow([i, *b[:8], int(b.hz), int(b.full)])


if __name__ == "__main__":
    if sys.argv[1:] == ["--plan"]:
        plan()
    else:
        data = sorted(
            rows(sys.argv[1:]),
            key=lambda r: (r["phase"], r["seed"], r["scale"], r["disk"], r["migration"], r["age"]),
        )
        summary(data)
        paired(data)
        export(data)
