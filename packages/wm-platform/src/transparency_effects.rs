use windows::{
  System::Power::{EnergySaverStatus, PowerManager},
  UI::ViewManagement::UISettings,
};

/// Whether Windows draws transparency effects: they are on in its settings
/// and not paused by its energy saver.
///
/// Without them, a host backdrop brush doesn't show what is behind it.
pub(crate) fn transparency_effects_enabled() -> bool {
  let is_on = UISettings::new()
    .and_then(|settings| settings.AdvancedEffectsEnabled())
    .unwrap_or_else(|err| {
      tracing::debug!("Failed to read the transparency setting: {err}.");
      false
    });

  let is_saving_energy = PowerManager::EnergySaverStatus()
    .is_ok_and(|status| status == EnergySaverStatus::On);

  is_on && !is_saving_energy
}
