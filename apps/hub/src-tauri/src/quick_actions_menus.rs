use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io::{self, Write},
    path::Path,
    sync::atomic::{AtomicU64, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

use nexo_protocol::{AppInfo, MenuItem};
use serde::{Deserialize, Serialize};

const FILE_NAME: &str = "quick-actions-menus.json";
const VERSION: u64 = 1;
static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct Action {
    pub id: String,
    pub label: String,
}

impl From<&MenuItem> for Action {
    fn from(item: &MenuItem) -> Self {
        Self {
            id: item.id.clone(),
            label: item.label.clone(),
        }
    }
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct CachedMenu {
    pub name: String,
    pub items: Vec<Action>,
    pub seen_at: String,
}

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
pub(crate) struct MenuCache {
    version: u64,
    pub apps: BTreeMap<String, CachedMenu>,
}

impl Default for MenuCache {
    fn default() -> Self {
        Self {
            version: VERSION,
            apps: BTreeMap::new(),
        }
    }
}

impl MenuCache {
    pub(crate) fn load(directory: &Path) -> Self {
        fs::read(directory.join(FILE_NAME))
            .ok()
            .and_then(|bytes| serde_json::from_slice::<Self>(&bytes).ok())
            .filter(|cache| cache.version == VERSION)
            .unwrap_or_default()
    }

    /// Cache what the settings tab can use; enabled and checked state stays live.
    pub(crate) fn merge(
        &mut self,
        app: &AppInfo,
        items: &[MenuItem],
        now: impl FnOnce() -> String,
    ) -> bool {
        if self.apps.get(&app.id).is_some_and(|cached| {
            cached.items.len() == items.len()
                && cached
                    .items
                    .iter()
                    .zip(items)
                    .all(|(cached, live)| cached.id == live.id && cached.label == live.label)
        }) {
            return false;
        }
        self.apps.insert(
            app.id.clone(),
            CachedMenu {
                name: app.name.clone(),
                items: items.iter().map(Action::from).collect(),
                seen_at: now(),
            },
        );
        true
    }

    fn serialize(&self) -> serde_json::Result<Vec<u8>> {
        serde_json::to_vec_pretty(self)
    }

    pub(crate) fn write(&self, directory: &Path) -> io::Result<()> {
        let bytes = self.serialize().map_err(io::Error::other)?;
        fs::create_dir_all(directory)?;
        let temporary = directory.join(format!(
            ".{FILE_NAME}.{}.{}.tmp",
            std::process::id(),
            NEXT_TEMP.fetch_add(1, Ordering::Relaxed)
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)?;
        let result = file.write_all(&bytes).and_then(|()| file.sync_all());
        drop(file);
        let result = result.and_then(|()| fs::rename(&temporary, directory.join(FILE_NAME)));
        if result.is_err() {
            let _ = fs::remove_file(temporary);
        }
        result
    }
}

pub(crate) fn rfc3339(time: SystemTime) -> String {
    let seconds = time
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
        .min(253_402_300_799); // Last second of 9999.
    // Count Gregorian 400-year cycles using a March-based year to put leap day last.
    let days = seconds / 86_400 + 719_468;
    let era = days / 146_097;
    let day_of_era = days % 146_097;
    let year_of_era =
        (day_of_era - day_of_era / 1_460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let march_month = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * march_month + 2) / 5 + 1;
    let month = if march_month < 10 {
        march_month + 3
    } else {
        march_month - 9
    };
    let year = era * 400 + year_of_era + u64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        seconds / 3_600 % 24,
        seconds / 60 % 60,
        seconds % 60
    )
}

#[cfg(test)]
#[path = "quick_actions_menus_tests.rs"]
mod tests;
