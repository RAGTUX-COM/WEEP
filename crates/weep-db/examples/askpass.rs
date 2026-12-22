//! WEEP's askpass on its own (`weep_db::ssh::askpass_main`), for the tests'
//! SSH tunnels: the app's executable does the same before anything else.

fn main() {
    std::process::exit(weep_db::ssh::askpass_main().unwrap_or(2));
}
