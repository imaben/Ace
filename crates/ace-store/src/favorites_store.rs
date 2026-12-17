use crate::paths::{ensure_dirs, favorites_path};
use ace_core::{AceError, AceResult, FavoritesTree};

pub fn load_favorites() -> AceResult<FavoritesTree> {
    ensure_dirs().map_err(|e| AceError::Io(e.to_string()))?;
    let path = favorites_path();
    if !path.exists() {
        return Ok(FavoritesTree::new());
    }
    let raw = std::fs::read_to_string(&path).map_err(|e| AceError::Io(e.to_string()))?;
    serde_json::from_str(&raw).map_err(|e| AceError::Message(e.to_string()))
}

pub fn save_favorites(tree: &FavoritesTree) -> AceResult<()> {
    ensure_dirs().map_err(|e| AceError::Io(e.to_string()))?;
    write_tree(tree, &favorites_path())
}

fn write_tree(tree: &FavoritesTree, path: &std::path::Path) -> AceResult<()> {
    let raw = serde_json::to_string_pretty(tree)?;
    use std::io::Write;
    let mut file =
        tempfile::NamedTempFile::new_in(path.parent().unwrap_or_else(|| std::path::Path::new(".")))
            .map_err(|e| AceError::Io(e.to_string()))?;
    file.write_all(raw.as_bytes())
        .and_then(|_| file.as_file().sync_all())
        .map_err(|e| AceError::Io(e.to_string()))?;
    file.persist(path)
        .map_err(|e| AceError::Io(e.to_string()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ace_core::{ConnectionInfo, FavoriteNode};

    #[test]
    fn move_and_ungroup_round_trip_through_existing_format() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("favorites.json");
        let mut tree = FavoritesTree::new();
        let mut info = ConnectionInfo::mysql_local();
        info.keychain_id = Some(info.id.to_string());
        info.color_index = 2;
        let id = info.id;
        let group = FavoriteNode::group("production");
        let gid = group.id();
        tree.add_root(group);
        tree.add_root(FavoriteNode::connection(info.clone()));
        write_tree(&tree, &path).unwrap();
        tree.move_node(id, Some(gid), None).unwrap();
        write_tree(&tree, &path).unwrap();
        let read =
            || serde_json::from_slice::<FavoritesTree>(&std::fs::read(&path).unwrap()).unwrap();
        let mut next = read();
        assert_eq!(next.parent_of(id), Some(gid));
        next.ungroup(gid).unwrap();
        write_tree(&next, &path).unwrap();
        assert_eq!(read().roots, vec![FavoriteNode::connection(info)]);
    }
}
