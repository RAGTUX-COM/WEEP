use weep_settings::Settings;
use weep_terminal::{profile::SYSTEM, Profile};

pub(crate) struct Entry {
    pub profile: Profile,
    pub system: bool,
    pub selected: bool,
}

impl Entry {
    pub fn key(&self) -> &str {
        if self.system {
            SYSTEM
        } else {
            &self.profile.name
        }
    }
}

pub(crate) fn entries(settings: &Settings, found: &[Profile]) -> Vec<Entry> {
    merge(
        Profile::from_setting(settings.terminal_profiles()),
        found,
        settings.terminal_profile_default(),
    )
}

fn merge(custom: Vec<Profile>, found: &[Profile], name: Option<&str>) -> Vec<Entry> {
    let mut entries: Vec<_> = custom
        .into_iter()
        .map(|profile| Entry {
            profile,
            system: false,
            selected: false,
        })
        .collect();
    for (i, profile) in found.iter().enumerate() {
        let named = |name: &str| entries.iter().any(|e| e.key().eq_ignore_ascii_case(name));
        let system = i == 0 && !named(SYSTEM);
        if !system && named(&profile.name) {
            continue;
        }
        entries.push(Entry {
            profile: profile.clone(),
            system,
            selected: false,
        });
    }
    let selected = name
        .and_then(|name| {
            entries.iter().position(|row| {
                row.key().eq_ignore_ascii_case(name) || row.profile.name.eq_ignore_ascii_case(name)
            })
        })
        .unwrap_or(0);
    if let Some(entry) = entries.get_mut(selected) {
        entry.selected = true;
    }
    entries
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profile(name: &str) -> Profile {
        Profile::new(name, format!("/bin/{name}"), vec![])
    }

    #[test]
    fn system_opens_the_shell_shown_even_with_extra_profiles() {
        let custom = Profile::new("tools", "/bin/sh", vec!["-l".into()]);
        let found = [profile("sh"), profile("bash")];
        for name in [Some("system"), Some("SH")] {
            let entries = merge(vec![custom.clone()], &found, name);
            assert_eq!(
                entries.iter().map(Entry::key).collect::<Vec<_>>(),
                ["tools", "system", "bash"]
            );
            assert!(entries[1].selected);
            assert_eq!(entries[1].profile, found[0]);
        }
        for name in [None, Some("missing"), Some("TOOLS")] {
            let entries = merge(vec![custom.clone()], &found, name);
            assert!(entries[0].selected);
            assert_eq!(entries[0].profile, custom);
        }
    }

    #[test]
    fn a_named_shell_and_its_system_version_can_be_chosen_separately() {
        let custom = Profile::new("SH", "/bin/sh", vec!["-l".into()]);
        let found = [profile("sh")];
        let select = |name| {
            merge(vec![custom.clone()], &found, Some(name))
                .into_iter()
                .find(|row| row.selected)
                .unwrap()
                .profile
        };
        assert_eq!(select("sh"), custom);
        assert_eq!(select("system"), found[0]);
    }

    #[test]
    fn named_profiles_override_matching_aliases_without_hiding_the_system_shell() {
        let found = [profile("sh"), profile("bash")];
        let custom = vec![profile("System"), profile("BASH")];
        let entries = merge(custom, &found, Some("system"));
        assert_eq!(
            entries.iter().map(Entry::key).collect::<Vec<_>>(),
            ["System", "BASH", "sh"]
        );
        assert!(entries[0].selected);
        assert!(!entries[0].system);
        assert!(merge(vec![], &[], None).is_empty());
    }
}
