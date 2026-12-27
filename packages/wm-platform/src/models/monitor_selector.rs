use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize};

/// A monitor as the config and commands refer to it.
#[derive(Clone, Debug, Eq, PartialEq, Serialize)]
#[serde(untagged)]
pub enum MonitorSelector {
  /// Its number, from 0 left to right.
  Number(usize),
  /// A name of its device, which it keeps wherever it is placed.
  Name(String),
}

impl MonitorSelector {
  /// Whether it refers to the monitor numbered `number` whose device goes
  /// by `names`.
  ///
  /// May hold for several: monitors of one model share a hardware ID.
  #[must_use]
  pub fn matches<'a>(
    &self,
    number: usize,
    names: impl IntoIterator<Item = &'a str>,
  ) -> bool {
    match self {
      Self::Number(wanted) => *wanted == number,
      Self::Name(wanted) => names.into_iter().any(|name| {
        bare_name(name).eq_ignore_ascii_case(bare_name(wanted))
      }),
    }
  }
}

/// `name` without the prefix Windows gives device names (`\\.\DISPLAY1`)
/// and paths (`\\?\DISPLAY#...`), awkward to escape in a config.
fn bare_name(name: &str) -> &str {
  [r"\\.\", r"\\?\"]
    .iter()
    .find_map(|prefix| name.strip_prefix(prefix))
    .unwrap_or(name)
}

impl fmt::Display for MonitorSelector {
  fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
    match self {
      Self::Number(number) => number.fmt(f),
      Self::Name(name) => name.fmt(f),
    }
  }
}

impl FromStr for MonitorSelector {
  type Err = crate::ParseError;

  /// Parses a number, taking any other text as a name.
  fn from_str(unparsed: &str) -> Result<Self, crate::ParseError> {
    let value = unparsed.trim();
    if value.is_empty() {
      return Err(crate::ParseError::MonitorSelector);
    }

    Ok(
      value
        .parse()
        .map_or_else(|_| Self::Name(value.to_string()), Self::Number),
    )
  }
}

/// Deserialize a `MonitorSelector` from either a number or a string.
impl<'de> Deserialize<'de> for MonitorSelector {
  fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
  where
    D: Deserializer<'de>,
  {
    #[derive(Deserialize)]
    #[serde(
      untagged,
      expecting = "expected a monitor's number, or a name of its device"
    )]
    enum MonitorSelectorDe {
      Number(usize),
      Text(String),
    }

    match MonitorSelectorDe::deserialize(deserializer)? {
      MonitorSelectorDe::Number(number) => Ok(Self::Number(number)),
      MonitorSelectorDe::Text(text) => {
        text.parse().map_err(serde::de::Error::custom)
      }
    }
  }
}

#[cfg(test)]
mod tests {
  use super::MonitorSelector;

  const NAMES: [&str; 3] = [
    "DEL40A3",
    r"\\.\DISPLAY2",
    r"\\?\DISPLAY#DEL40A3#5&1234abcd&0&UID256#{e6f07b5f-ee97}",
  ];

  fn selector(text: &str) -> MonitorSelector {
    text.parse().expect("a selector")
  }

  #[test]
  fn numbers_and_names_are_told_apart() {
    assert_eq!(selector("1"), MonitorSelector::Number(1));
    assert_eq!(selector(" 12 "), MonitorSelector::Number(12));
    assert_eq!(
      selector("DEL40A3"),
      MonitorSelector::Name("DEL40A3".to_string())
    );
    assert!(" ".parse::<MonitorSelector>().is_err());
  }

  #[test]
  fn a_number_only_goes_by_the_order() {
    assert!(selector("1").matches(1, NAMES));
    assert!(!selector("2").matches(1, NAMES));
    assert!(!selector("1").matches(0, ["1"]));
  }

  #[test]
  fn a_name_is_any_of_the_devices_in_whole() {
    for name in NAMES {
      assert!(selector(name).matches(0, NAMES), "{name}");
      assert!(selector(&name.to_lowercase()).matches(0, NAMES), "{name}");
    }
    assert!(selector("DISPLAY2").matches(0, NAMES));

    for other in ["DEL40", "DISPLAY", "DISPLAY20", "GSM5B55"] {
      assert!(!selector(other).matches(0, NAMES), "{other}");
    }
  }
}
