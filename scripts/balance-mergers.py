# /// script
# requires-python = ">=3.11"
# dependencies = ["rebound==4.6.0"]
# ///
"""Bracket the effect of continuing past first contact for all four selected giants."""

import argparse
import json
import math
from concurrent.futures import ProcessPoolExecutor
from itertools import combinations
from pathlib import Path

from stability import THRESHOLD, axis, identity, integrate, simulation, write


def run(job):
    state, epsilon = job
    star = state["star_solar"]
    earth = state["earth_solar"]
    (tracked,) = [
        p
        for p in state["particles"]
        if 30 <= p["mass_me"] <= 6000 and 8 <= axis(star, earth, p) < 32
    ]
    sim = simulation(state, THRESHOLD, 0)
    sim.ri_ias15.epsilon = epsilon
    initial = identity(state, sim)
    total = sum(p.m for p in sim.particles)
    target = 10000
    status = integrate(sim, target)
    pair = []
    contact_year = ""
    if status == "contact":
        # IAS15 has synchronized Cartesian positions at detection. Do not
        # infer contact partners from a hybrid integrator's interrupted step.
        (contact,) = [
            (a, b)
            for a, b in combinations(sim.particles, 2)
            if math.dist(a.xyz, b.xyz) <= a.r + b.r
        ]
        pair = sorted(p.hash.value for p in contact)
        contact_year = sim.t
        # Replay from cutoff, changing only what happens at contact.
        sim = simulation(state, THRESHOLD, 0)
        sim.ri_ias15.epsilon = epsilon
        sim.collision_resolve = "merge"
        status = integrate(sim, target)
        assert sim.N - 1 < initial["particles"]

    def snapshot(target, status):
        assert math.isclose(total, sum(p.m for p in sim.particles), rel_tol=1e-13)
        planets = {p.hash.value: p for p in sim.particles[1:]}
        survivor = planets.get(tracked["id"])
        same = survivor is not None and survivor.m == tracked["mass_me"] * earth
        orbit = survivor.orbit(primary=sim.particles[0]) if same else None
        return {
            **initial,
            "epsilon": epsilon,
            "target_years": target,
            "years": sim.t,
            "status": status,
            "first_contact_10k": contact_year,
            "id_a": pair[0] if pair else "",
            "id_b": pair[1] if pair else "",
            "mergers": initial["particles"] - len(planets),
            "tracked": tracked["id"],
            "initial_axis_au": axis(star, earth, tracked),
            "unchanged_mass": int(same),
            "final_axis_au": orbit.a if same else "",
            "final_e": orbit.e if same else "",
        }

    output = [snapshot(target, status)]
    if status == "reached":
        sim.collision_resolve = "merge"
        output.append(snapshot(100000, integrate(sim, 100000)))
    return output


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("input", type=Path)
    parser.add_argument("--workers", type=int, default=3)
    args = parser.parse_args()
    states = [
        r["cutoff"]
        for r in json.loads(args.input.read_text())
        if r["cutoff"]["profile"] == "moderate"
    ]
    assert len(states) == 4
    jobs = [(s, eps) for eps in (1e-9, 1e-10) for s in states]
    with ProcessPoolExecutor(max_workers=args.workers) as pool:
        write("balance-mergers.csv", (row for group in pool.map(run, jobs) for row in group))


if __name__ == "__main__":
    main()
