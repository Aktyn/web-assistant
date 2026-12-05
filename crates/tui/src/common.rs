use std::path::{Path, PathBuf};

pub(crate) fn normalize_path(path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::CurDir => {}
            other => normalized.push(other.as_os_str()),
        }
    }
    if normalized.as_os_str().is_empty() {
        PathBuf::from(".")
    } else {
        normalized
    }
}

#[cfg(test)]
mod tests {
    use super::normalize_path;
    use std::path::{Path, PathBuf};

    #[test]
    fn normalize_path_strips_leading_current_directory() {
        assert_eq!(
            normalize_path(Path::new("./workflows")),
            PathBuf::from("workflows")
        );
    }

    #[test]
    fn normalize_path_strips_inner_current_directory_components() {
        assert_eq!(
            normalize_path(Path::new("a/./b/./c")),
            PathBuf::from("a/b/c")
        );
    }

    #[test]
    fn normalize_path_maps_current_directory_to_dot() {
        assert_eq!(normalize_path(Path::new(".")), PathBuf::from("."));
        assert_eq!(normalize_path(Path::new("./.")), PathBuf::from("."));
    }

    #[test]
    fn normalize_path_maps_empty_path_to_dot() {
        assert_eq!(normalize_path(Path::new("")), PathBuf::from("."));
    }

    #[test]
    fn normalize_path_keeps_parent_directory_components() {
        assert_eq!(
            normalize_path(Path::new("./../shared/workflows")),
            PathBuf::from("../shared/workflows")
        );
    }

    #[test]
    fn normalize_path_returns_absolute_paths_unchanged() {
        assert_eq!(
            normalize_path(Path::new("/tmp/./workflows")),
            PathBuf::from("/tmp/./workflows")
        );
    }
}
