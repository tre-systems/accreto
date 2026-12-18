//! Print checkpoints for comparison with the browser solver.
use accreto::HeadlessSystem;

fn main() {
    let mut args = std::env::args().skip(1);
    let scenario = args.next().expect("scenario");
    let seed = args.next().expect("seed");
    let physics = args.next().expect("physics version");
    let mut run = HeadlessSystem::new(&scenario, &seed, None, None).unwrap();
    run.set_physics_version(&physics).unwrap();
    for target in args {
        let json = run.run_to(target.parse().unwrap()).unwrap();
        let state: serde_json::Value = serde_json::from_str(&json).unwrap();
        println!(
            "{}",
            serde_json::json!({
                "version": state["physics_version"],
                "age": state["age_myr"],
                "impacts": state["total_impacts"],
                "planets": state["planet_count"],
                "fingerprint": run.formation_fingerprint(),
            })
        );
    }
}
