# /// script
# requires-python = ">=3.11"
# dependencies = ["rebound==4.6.0"]
# ///
"""Independent gravitational continuations of browser states at gas torque cutoff."""

import argparse
import csv
import json
import math
import statistics
import sys
from pathlib import Path

import rebound

DATA = Path("static/data")
THRESHOLD = 0.12
GIANT = 30.0


def axis(star, earth, p):
    """Two-body osculating axis in AU from host-relative Cartesian vectors."""
    return 1 / (
        2 / math.hypot(*p["pos_au"])
        - (math.hypot(*p["vel_au_yr"]) / math.tau) ** 2 / (star + p["mass_me"] * earth)
    )


def simulation(state, minimum, resolution):
    """Use adaptive IAS15 at resolution 0, otherwise a fixed base step in MERCURIUS."""
    sim = rebound.Simulation()
    sim.G = math.tau**2  # AU, solar mass, Accreto year
    star = state["star_solar"]
    earth = state["earth_solar"]
    sim.add(m=star, r=state["star_radius_au"], hash=0)
    for p in state["particles"]:
        if p["mass_me"] < minimum:
            continue
        x, y, z = p["pos_au"]
        vx, vy, vz = p["vel_au_yr"]
        sim.add(
            m=p["mass_me"] * earth,
            r=p["radius_au"],
            hash=p["id"],
            x=x,
            y=y,
            z=z,
            vx=vx,
            vy=vy,
            vz=vz,
        )
        a = axis(star, earth, p)
        assert a > 0 and math.isclose(a, sim.particles[-1].orbit(primary=sim.particles[0]).a)
    sim.move_to_com()
    host = sim.particles[0]
    periods = [p.orbit(primary=host).P for p in sim.particles[1:]]
    sim.integrator = "mercurius" if resolution else "ias15"
    sim.dt = min(periods) / (resolution or 100)
    # Default REBOUND collision action halts before applying any collision outcome.
    sim.collision = "direct"
    sim.exit_max_distance = 500.0
    return sim


def integrate(sim, target):
    try:
        sim.integrate(target, exact_finish_time=1)
    except rebound.Escape:
        return "distance"
    except rebound.Collision:
        return "contact"
    assert math.isclose(sim.t, target, abs_tol=1e-10)
    return "reached"


def identity(state, sim):
    return {"seed": state["seed"], "profile": state["profile"], "particles": sim.N - 1}


def controls(record):
    state = record["cutoff"]
    sim = simulation(state, 0, 0)
    e0 = sim.energy()
    counted = {p["id"] for p in state["particles"] if p["mass_me"] >= THRESHOLD}
    for actual in record["controls"]:
        target = actual["post_gas_years"]
        status = integrate(sim, target)
        row = dict(
            **identity(state, sim),
            target_years=round(target, 6),
            years=sim.t,
            status=status,
            accreto_impacts=actual["impacts_since_cutoff"],
            initial_planets=len(counted),
            matched="",
            median_da="",
            max_da="",
            max_position_au="",
            max_dm_me="",
            energy_error="",
        )
        if status != "reached":
            yield row
            return
        planets = {p["id"]: p for p in actual["particles"] if p["id"] in counted}
        offsets, distances, masses = [], [], []
        host = sim.particles[0]
        for b in sim.particles[1:]:
            if (p := planets.get(b.hash.value)) is None:
                continue
            a = axis(actual["star_solar"], actual["earth_solar"], p)
            ref = b.orbit(primary=host).a
            if a <= 0 or ref <= 0:
                continue
            offsets.append(abs(a / ref - 1))
            distances.append(math.dist((b - host).xyz, p["pos_au"]))
            masses.append(abs(b.m / state["earth_solar"] - p["mass_me"]))
        row.update(
            matched=len(offsets),
            median_da=statistics.median(offsets),
            max_da=max(offsets),
            max_position_au=max(distances),
            max_dm_me=max(masses),
            energy_error=abs(sim.energy() / e0 - 1),
        )
        yield row


def long_run(record, minimum, resolution):
    state = record["cutoff"]
    sim = simulation(state, minimum, resolution)
    dt = sim.dt
    e0 = sim.energy()
    initial = {p.hash.value: p.orbit(primary=sim.particles[0]).a for p in sim.particles[1:]}
    for target in [10000, 100000, 1000000] if minimum == GIANT else [10000]:
        status = integrate(sim, target)
        row = dict(
            **identity(state, sim),
            min_me=minimum,
            steps_per_period=resolution or "",
            dt_years=dt,
            target_years=target,
            years=sim.t,
            status=status,
            bound="",
            max_da="",
            max_e="",
            energy_error="",
        )
        # A collision interrupt can be inside a hybrid substep, when the coordinates
        # need not be synchronized. Never use partial states for energy diagnostics.
        if status != "reached":
            yield row
            return
        host = sim.particles[0]
        orbits = {p.hash.value: p.orbit(primary=host) for p in sim.particles[1:]}
        row.update(
            bound=sum(o.a > 0 for o in orbits.values()),
            max_da=max(abs(o.a / initial[i] - 1) for i, o in orbits.items()),
            max_e=max(o.e for o in orbits.values()),
            energy_error=abs(sim.energy() / e0 - 1),
        )
        yield row


def write(name, rows):
    with open(name, "w", newline="") as stream:
        writer = None
        for row in rows:
            if writer is None:
                writer = csv.DictWriter(stream, fieldnames=row.keys(), lineterminator="\n")
                writer.writeheader()
            writer.writerow(row)
            stream.flush()
            print(
                name,
                row["seed"],
                row["profile"],
                row["status"],
                f"{row['years']:.4g}",
                file=sys.stderr,
                flush=True,
            )


def tolerances():
    """Restart the adaptive solver from each selected state at four error tolerances."""
    records = json.loads((DATA / "stability-states.json").read_text())
    states = [r["cutoff"] for r in records if r["cutoff"]["seed"] in {"183000241", "183000265", "183000397"}]
    states.extend(r["cutoff"] for r in json.loads((DATA / "stability-matched.json").read_text()))
    for state in sorted(states, key=lambda s: (s["seed"], s["profile"])):
        for epsilon in [1e-9, 1e-10, 1e-11, 1e-12]:
            sim = simulation(state, THRESHOLD, 0)
            sim.ri_ias15.epsilon = epsilon
            initial = sim.energy()
            status = integrate(sim, 10_000)
            yield {
                "seed": state["seed"],
                "profile": state["profile"],
                "epsilon": epsilon,
                "status": status,
                "years": sim.t,
                "energy": abs(sim.energy() / initial - 1) if status == "reached" else "",
            }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("mode", choices=("export", "controls", "long", "adaptive", "matched", "tolerances"))
    parser.add_argument("source", type=Path, nargs="?")
    args = parser.parse_args()
    if args.mode == "tolerances":
        if args.source:
            parser.error("tolerances uses both published state files")
        write("stability-tolerances.csv", tolerances())
        return
    if args.mode == "matched":
        if args.source:
            records = [json.loads(line) for line in args.source.read_text().splitlines()]
            assert len(records) == 4 and all(r["cutoff"]["seed"] == "189000009" for r in records)
            Path("stability-matched.json").write_text(
                json.dumps(records, separators=(",", ":")) + "\n"
            )
        else:
            records = json.loads((DATA / "stability-matched.json").read_text())
        write(
            "stability-matched.csv",
            (row for r in records for n in (40, 80, 0) for row in long_run(r, THRESHOLD, n)),
        )
        return
    if args.source is None:
        args.source = DATA / "stability-states.json"
    if args.mode == "export":
        records = [json.loads(line) for line in args.source.read_text().splitlines()]
        assert len(records) == 7
        Path("stability-states.json").write_text(json.dumps(records, separators=(",", ":")) + "\n")
        return
    records = json.loads(args.source.read_text())
    if args.mode == "controls":
        write("stability-controls.csv", (row for rec in records for row in controls(rec)))
    else:
        # Repeat from t=0 with adaptive direct integration, including cases
        # where the two hybrid step sizes produce different outcomes.
        adaptive = args.mode == "adaptive"
        resolutions = (0,) if adaptive else (40, 80)
        write(
            "stability-adaptive.csv" if adaptive else "stability.csv",
            (
                row
                for m in (GIANT, THRESHOLD)
                for record in records
                if any(p["mass_me"] >= m for p in record["cutoff"]["particles"])
                for n in resolutions
                for row in long_run(record, m, n)
            ),
        )


if __name__ == "__main__":
    main()
