/// Two-layer latest-change-wins merge for a single metadata field.
///
/// - If `new_parsed != old_cached`, the file was modified externally for this field:
///   update `cached` to `new_parsed` and clear `override` (`None`) so the latest change wins.
/// - If `new_parsed == old_cached`, the file did not change this field:
///   preserve any existing web UI `override`.
pub fn merge_field<T: PartialEq + Clone>(
    old_cached: &T,
    old_override: &Option<T>,
    new_parsed: &T,
) -> (T, Option<T>) {
    if new_parsed != old_cached {
        (new_parsed.clone(), None)
    } else {
        (old_cached.clone(), old_override.clone())
    }
}

/// Variant for optional metadata fields (`Option<T>`).
pub fn merge_opt_field<T: PartialEq + Clone>(
    old_cached: &Option<T>,
    old_override: &Option<T>,
    new_parsed: &Option<T>,
) -> (Option<T>, Option<T>) {
    if new_parsed != old_cached {
        (new_parsed.clone(), None)
    } else {
        (old_cached.clone(), old_override.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn preserves_ui_override_when_file_tag_unchanged() {
        let old_cached = "Old Title".to_string();
        let old_override = Some("UI Edited Title".to_string());
        let new_parsed = "Old Title".to_string();
        let (cached, ovr) = merge_field(&old_cached, &old_override, &new_parsed);
        assert_eq!(cached, "Old Title");
        assert_eq!(ovr.as_deref(), Some("UI Edited Title"));
    }

    #[test]
    fn file_change_supersedes_older_ui_override() {
        let old_cached = "Old Title".to_string();
        let old_override = Some("UI Edited Title".to_string());
        let new_parsed = "Externally Updated Title".to_string();
        let (cached, ovr) = merge_field(&old_cached, &old_override, &new_parsed);
        assert_eq!(cached, "Externally Updated Title");
        assert_eq!(ovr, None);
    }
}
