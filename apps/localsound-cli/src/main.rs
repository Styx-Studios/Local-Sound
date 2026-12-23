//! `localsound-cli`: Local Sound without a window. See the library crate for the commands.

#![deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo, clippy::unreachable)]

fn main() {
    // The control token's variable leaves the environment first thing, whatever the subcommand, so no
    // process started from here, by any crate, inherits it.
    let token_variable = match localsound_automation::channel_name() {
        Ok(name) => {
            let value = std::env::var_os(name.env_var());
            // SAFETY: this is the first statement of `main`: no thread of this program exists yet and
            // no static of it starts one, so nothing else reads or writes the environment.
            #[allow(unsafe_code, reason = "removing the token's variable before any thread exists")]
            unsafe {
                std::env::remove_var(name.env_var());
            }
            value
        }
        // A constant name: never refused.
        Err(_) => None,
    };
    // `args_os`, not `args`: a non-Unicode argument must reach clap, not panic before anything is printed.
    let code = localsound_cli::run_with_token_variable(std::env::args_os().skip(1), token_variable, &mut std::io::stdout(), &mut std::io::stderr());
    std::process::exit(code);
}
