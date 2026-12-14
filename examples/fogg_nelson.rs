//! Controlled Scenario I analogue. Optional arguments are duration in orbital years,
//! planetesimal count, minimum steps per orbit and number of paired seeds.
use accreto::physics::experiments::Sweep;
fn main() {
    let control = std::env::args().any(|a| a == "--control");
    let mut args = std::env::args().skip(1).filter(|a| a != "--control");
    let orbital_years = args.next().map(|v| v.parse().unwrap()).unwrap_or(114.);
    let planetesimals = args.next().map(|v| v.parse().unwrap()).unwrap_or(64);
    let steps_per_orbit = args.next().map(|v| v.parse().unwrap()).unwrap_or(48);
    let n = args.next().map(|v| v.parse().unwrap()).unwrap_or(6);
    println!(
        "seed,giants,orbital_years,planetesimals,steps_per_orbit,physical_contact,interior,exterior,giant,star,ejected,unresolved,debris,residual"
    );
    std::thread::scope(|scope| {
        for seed in 7007..7007 + n {
            scope.spawn(move || {
                for physical_contact in [false, true] {
                    for giants in [1, 2] {
                        let trial = Sweep {
                            seed, giants, planetesimals, orbital_years, steps_per_orbit, physical_contact
                        };
                        let r=trial.measure(control);
                        println!(
                            "{seed},{giants},{orbital_years},{planetesimals},{steps_per_orbit},{physical_contact},{:.8},{:.8},{:.8},{:.8},{:.8},{:.8},{:.8},{:.5e}",
                            r.interior,r.exterior,r.giant,r.star,r.ejected,r.unresolved,r.debris,r.residual()
                        );
                    }
                }
            });
        }
    });
}
