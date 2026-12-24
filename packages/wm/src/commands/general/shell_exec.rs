use std::path::Path;

use anyhow::Context;

use crate::wm_state::WmState;

pub fn shell_exec(
  command: &str,
  hide_window: bool,
  state: &WmState,
) -> anyhow::Result<()> {
  let expanded_command = state.dispatcher.expand_env_strings(command)?;
  let (program, args) = parse_command(&expanded_command)?;
  tracing::info!(
    "Parsed command program: '{}', args: '{}'.",
    program,
    args
  );

  // NOTE: The standard library's `Command::new` is not used because it
  // launches the program as a subprocess. This prevents cleanup of handles
  // held by our process (e.g. the IPC server port) until the subprocess
  // exits.
  //
  // `ShellExecuteExW` can also launch programs from the App Paths registry
  // (`HKLM\SOFTWARE\Microsoft\Windows\CurrentVersion\App Paths`), like
  // `chrome` without it being in $PATH.
  let home_dir =
    std::env::home_dir().context("Unable to get home directory.")?;
  let result = state.dispatcher.shell_execute_ex(
    &program,
    &args,
    &home_dir,
    hide_window,
  );

  result.map_err(|err| {
    anyhow::anyhow!(
      "Shell exec failed for '{command}'. Make sure the program exists and is \
      accessible from your shell. Error: {err}",
    )
  })?;

  Ok(())
}

/// Parses a command string into a program name/path and arguments, once
/// its environment variables are expanded. If the command string is a
/// path, a file extension is required.
///
/// This is similar to the `SHEvaluateSystemCommandTemplate` Win32
/// function. It also parses program name/path and arguments, but can't
/// handle `/` as file path delimiters and it errors for certain programs
/// (e.g. `code`).
///
/// Returns a tuple containing the program name/path and arguments.
///
/// # Examples
///
/// ```ignore
/// let (prog, args) = parse_command("code .")?;
/// assert_eq!(prog, "code");
/// assert_eq!(args, ".");
///
/// let (prog, args) = parse_command(
///   r#"C:\Program Files\Git\git-bash --cd=C:\Users\larsb\.glaze-wm"#,
/// )?;
/// assert_eq!(prog, r#"C:\Program Files\Git\git-bash"#);
/// assert_eq!(args, r#"--cd=C:\Users\larsb\.glaze-wm"#);
/// ```
fn parse_command(command: &str) -> anyhow::Result<(String, String)> {
  let command_parts = command.split_whitespace().collect::<Vec<_>>();

  // If the command starts with double quotes, then the program name/path
  // is wrapped in double quotes (e.g. `"C:\path\to\app.exe" --flag`).
  if let Some(quoted) = command.trim_start().strip_prefix('"') {
    let (program, args) = quoted.split_once('"').with_context(|| {
      format!(
        "Shell exec failed for '{command}': command doesn't have an ending `\"`."
      )
    })?;

    return Ok((program.to_string(), args.trim().to_string()));
  }

  // The first part is the program name if it doesn't contain a slash or
  // backslash.
  if let Some(first_part) = command_parts.first() {
    if !first_part.contains(&['/', '\\'][..]) {
      let args = command_parts[1..].join(" ");
      return Ok(((*first_part).to_string(), args));
    }
  }

  let mut cumulative_path = Vec::new();

  // Lastly, iterate over the command until a valid file path is found.
  for (part_index, &part) in command_parts.iter().enumerate() {
    cumulative_path.push(part);

    if Path::new(&cumulative_path.join(" ")).is_file() {
      return Ok((
        cumulative_path.join(" "),
        command_parts[part_index + 1..].join(" "),
      ));
    }
  }

  anyhow::bail!(
    "Shell exec failed for '{command}': program path is not valid."
  )
}

#[cfg(test)]
mod tests {
  use super::parse_command;

  /// The program and arguments `command` is split into.
  fn parsed(command: &str) -> (String, String) {
    parse_command(command).expect("valid command")
  }

  fn split(program: &str, args: &str) -> (String, String) {
    (program.to_string(), args.to_string())
  }

  #[test]
  fn a_quoted_program_ends_at_its_closing_quote() {
    assert_eq!(
      parsed(r#""C:\Program Files\App\app.exe""#),
      split(r"C:\Program Files\App\app.exe", "")
    );
    assert_eq!(
      parsed(r#""C:\Program Files\App\app.exe" --flag "a b""#),
      split(r"C:\Program Files\App\app.exe", r#"--flag "a b""#)
    );
    assert!(parse_command(r#""C:\Program Files\App\app.exe"#).is_err());
  }

  #[test]
  fn a_program_name_is_the_first_word() {
    assert_eq!(parsed("code ."), split("code", "."));
    assert_eq!(
      parsed("taskkill /IM zebar.exe /F"),
      split("taskkill", "/IM zebar.exe /F")
    );
  }
}
