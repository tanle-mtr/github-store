use crate::utils::version_math as vm;

#[derive(Debug, Clone, Default)]
pub struct InstalledInfo {
    pub tag: Option<String>,
    pub version_name: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct StoredInfo {
    pub latest_tag: Option<String>,
    pub published_at: Option<String>,
    pub was_update_available: bool,
    pub latest_release_id: Option<i64>,
    pub latest_asset_id: Option<i64>,
    pub latest_asset_digest: Option<String>,
    pub latest_asset_size: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct MatchedInfo {
    pub tag: String,
    pub published_at: Option<String>,
    pub is_prerelease: bool,
    pub release_id: Option<i64>,
    pub asset_id: Option<i64>,
    pub asset_digest: Option<String>,
    pub asset_size: Option<u64>,
}

#[derive(Debug, Clone, Default)]
pub struct BoundInfo {
    pub asset_id: Option<i64>,
    pub asset_digest: Option<String>,
    pub release_published_at: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VerdictResult {
    pub is_update_available: bool,
    pub skip_became_stale: bool,
    pub device_runs_matched_release: bool,
}

pub fn is_same_file(
    installed_asset_id: Option<i64>,
    installed_asset_digest: Option<&str>,
    matched_asset_id: Option<i64>,
    matched_asset_digest: Option<&str>,
) -> bool {
    if let (Some(id), Some(md)) = (installed_asset_digest, matched_asset_digest) {
        return id == md;
    }
    matches!((installed_asset_id, matched_asset_id), (Some(a), Some(b)) if a == b)
}

pub fn decide(
    installed: &InstalledInfo,
    stored: &StoredInfo,
    matched: &MatchedInfo,
    skipped_tag: Option<&str>,
    bound: Option<&BoundInfo>,
    self_attested_digest: Option<&str>,
) -> VerdictResult {
    let reconcilable = vm::versions_reconcilable(installed.tag.as_deref(), Some(&matched.tag));
    let matches_skipped = skipped_tag
        .map(|s| vm::is_exact_same_version(Some(&matched.tag), Some(s)))
        .unwrap_or(false);
    let published_at_advanced = vm::published_at_after(
        matched.published_at.as_deref(),
        stored.published_at.as_deref(),
    );
    let identity_advanced = vm::asset_build_changed(
        matched.release_id,
        matched.asset_id,
        matched.asset_digest.as_deref(),
        matched.asset_size,
        stored.latest_release_id,
        stored.latest_asset_id,
        stored.latest_asset_digest.as_deref(),
        stored.latest_asset_size,
    );

    let timestamp_tracked = vm::is_timestamp_tracked_tag(Some(&matched.tag));
    let skip_superseded_by_new_build =
        matches_skipped && timestamp_tracked && (published_at_advanced || identity_advanced);
    let skip_holds = matches_skipped && !skip_superseded_by_new_build;
    let skip_became_stale = skip_superseded_by_new_build
        || (skipped_tag.is_some()
            && !matches_skipped
            && !timestamp_tracked
            && !skipped_tag
                .map(|s| vm::is_timestamp_tracked_tag(Some(s)))
                .unwrap_or(false)
            && vm::is_version_newer(Some(&matched.tag), skipped_tag));

    let same_tag = vm::is_exact_same_version(Some(&matched.tag), installed.tag.as_deref());
    let used_timestamp_logic = timestamp_tracked
        || (same_tag && !reconcilable)
        || (!reconcilable && (matched.is_prerelease || vm::is_pre_release_tag(Some(&matched.tag))));

    let timestamp_would_report = if used_timestamp_logic {
        vm::should_report_timestamp_update(
            Some(&matched.tag),
            matched.published_at.as_deref(),
            stored.published_at.as_deref(),
            stored.was_update_available,
            stored.latest_tag.as_deref(),
            matched.asset_digest.as_deref(),
            matched.asset_size,
            stored.latest_asset_digest.as_deref(),
            stored.latest_asset_size,
            matched.release_id,
            matched.asset_id,
            stored.latest_release_id,
            stored.latest_asset_id,
            installed.tag.as_deref(),
        )
    } else {
        false
    };

    let device_runs_matched_release = !vm::is_opaque_marker(Some(&matched.tag))
        && vm::is_exact_same_version(installed.version_name.as_deref(), Some(&matched.tag));
    let device_runs_matched_commit = timestamp_tracked && device_runs_matched_release;
    let installed_is_commit = vm::is_timestamp_tracked_tag(installed.tag.as_deref())
        && !vm::is_opaque_marker(installed.tag.as_deref());
    let same_release_still_pending = stored.was_update_available
        && vm::is_exact_same_version(Some(&matched.tag), stored.latest_tag.as_deref());

    let tag_verdict = if used_timestamp_logic {
        timestamp_would_report
    } else if !reconcilable {
        installed_is_commit && (published_at_advanced || same_release_still_pending)
    } else {
        vm::is_version_newer(Some(&matched.tag), installed.tag.as_deref())
    };

    let tag_needs_self_attestation =
        timestamp_tracked || vm::detect_scheme(Some(&matched.tag)) == vm::Scheme::Unknown;
    let self_attested_same_file =
        if let (Some(sad), Some(mad)) = (self_attested_digest, matched.asset_digest.as_deref()) {
            if same_tag && tag_needs_self_attestation {
                Some(sad == mad)
            } else {
                None
            }
        } else {
            None
        };

    let bound_uses_timestamp =
        timestamp_tracked || vm::detect_scheme(Some(&matched.tag)) == vm::Scheme::Unknown;
    let bound_matches_installed_file = bound
        .map(|b| {
            is_same_file(
                b.asset_id,
                b.asset_digest.as_deref(),
                matched.asset_id,
                matched.asset_digest.as_deref(),
            )
        })
        .unwrap_or(false);
    let installed_bytes_differ = bound
        .map(|b| {
            vm::asset_build_changed(
                None,
                matched.asset_id,
                matched.asset_digest.as_deref(),
                None,
                None,
                b.asset_id,
                b.asset_digest.as_deref(),
                None,
            )
        })
        .unwrap_or(false);
    let same_tag_rebuild = same_tag
        && bound.is_some()
        && installed_bytes_differ
        && vm::published_at_after(
            matched.published_at.as_deref(),
            bound.and_then(|b| b.release_published_at.as_deref()),
        );

    let is_update_available = if skip_holds {
        false
    } else if same_tag_rebuild {
        true
    } else if device_runs_matched_commit {
        false
    } else if let Some(same) = self_attested_same_file {
        !same
    } else if device_runs_matched_release {
        false
    } else if bound_matches_installed_file {
        false
    } else if bound.is_none() || (reconcilable && !bound_uses_timestamp) {
        tag_verdict
    } else {
        let b = bound.unwrap();
        match b.release_published_at.as_deref() {
            None => tag_verdict,
            Some(rel_pub) => vm::published_at_after(matched.published_at.as_deref(), Some(rel_pub)),
        }
    };

    VerdictResult {
        is_update_available,
        skip_became_stale,
        device_runs_matched_release,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn basic_update_decisions() {
        let installed = InstalledInfo {
            tag: Some("v1.0.0".into()),
            version_name: Some("1.0.0".into()),
        };
        let stored = StoredInfo::default();
        let newer = MatchedInfo {
            tag: "v1.1.0".into(),
            published_at: Some("2026-12-01T00:00:00Z".into()),
            ..Default::default()
        };
        let r = decide(&installed, &stored, &newer, None, None, None);
        assert!(r.is_update_available);

        let skipped = decide(&installed, &stored, &newer, Some("1.1.0"), None, None);
        assert!(!skipped.is_update_available);

        let older = MatchedInfo {
            tag: "v0.9.0".into(),
            ..Default::default()
        };
        assert!(!decide(&installed, &stored, &older, None, None, None).is_update_available);
    }
}
