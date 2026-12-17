use super::{FavoriteNode, FavoritesTree};
use uuid::Uuid;

impl FavoriteNode {
    pub fn connection_count(&self) -> usize {
        match self {
            Self::Connection { .. } => 1,
            Self::Group { children, .. } => children.iter().map(Self::connection_count).sum(),
        }
    }
}

impl FavoritesTree {
    pub fn search_with_paths(
        &self,
        query: &str,
        ungrouped: &str,
    ) -> Vec<(&super::ConnectionInfo, String)> {
        fn visit<'a>(
            nodes: &'a [FavoriteNode],
            path: &str,
            ungrouped: &str,
            tokens: &[String],
            hits: &mut Vec<(&'a super::ConnectionInfo, String)>,
        ) {
            for node in nodes {
                match node {
                    FavoriteNode::Connection { info } => {
                        let label = if path.is_empty() { ungrouped } else { path };
                        let text = format!("{} {} {}", info.name, info.host, label).to_lowercase();
                        if tokens.iter().all(|token| text.contains(token)) {
                            hits.push((info, label.into()));
                        }
                    }
                    FavoriteNode::Group { name, children, .. } => {
                        let next = if path.is_empty() {
                            name.clone()
                        } else {
                            format!("{path} / {name}")
                        };
                        visit(children, &next, ungrouped, tokens, hits);
                    }
                }
            }
        }
        let tokens: Vec<_> = query.split_whitespace().map(str::to_lowercase).collect();
        let mut hits = Vec::new();
        visit(&self.roots, "", ungrouped, &tokens, &mut hits);
        hits
    }

    pub fn node(&self, id: Uuid) -> Option<&FavoriteNode> {
        fn find(nodes: &[FavoriteNode], id: Uuid) -> Option<&FavoriteNode> {
            for n in nodes {
                if n.id() == id {
                    return Some(n);
                }
                if let FavoriteNode::Group { children, .. } = n {
                    if let Some(found) = find(children, id) {
                        return Some(found);
                    }
                }
            }
            None
        }
        find(&self.roots, id)
    }

    pub fn parent_of(&self, id: Uuid) -> Option<Uuid> {
        fn parent(nodes: &[FavoriteNode], id: Uuid) -> Option<Uuid> {
            for n in nodes {
                if let FavoriteNode::Group {
                    id: gid, children, ..
                } = n
                {
                    if children.iter().any(|c| c.id() == id) {
                        return Some(*gid);
                    }
                    if let Some(p) = parent(children, id) {
                        return Some(p);
                    }
                }
            }
            None
        }
        parent(&self.roots, id)
    }

    pub fn groups(&self) -> Vec<(Uuid, String)> {
        fn collect(nodes: &[FavoriteNode], prefix: &str, out: &mut Vec<(Uuid, String)>) {
            for n in nodes {
                if let FavoriteNode::Group {
                    id, name, children, ..
                } = n
                {
                    let path = format!("{prefix}{name}");
                    out.push((*id, path.clone()));
                    collect(children, &format!("{path} / "), out);
                }
            }
        }
        let mut out = vec![];
        collect(&self.roots, "", &mut out);
        out
    }

    pub fn expand_path(&mut self, mut parent: Option<Uuid>) {
        while let Some(id) = parent {
            if let Some(FavoriteNode::Group { expanded, .. }) = self.find_mut(id) {
                *expanded = true;
            }
            parent = self.parent_of(id);
        }
    }

    fn children_mut(&mut self, parent: Option<Uuid>) -> Option<&mut Vec<FavoriteNode>> {
        match parent {
            None => Some(&mut self.roots),
            Some(p) => match self.find_mut(p)? {
                FavoriteNode::Group { children, .. } => Some(children),
                _ => None,
            },
        }
    }

    pub fn insert_into(&mut self, parent: Option<Uuid>, node: FavoriteNode) -> Option<()> {
        self.children_mut(parent)?.push(node);
        self.expand_path(parent);
        Some(())
    }

    /// Validate the full destination before detaching the node. None denotes the root.
    pub fn move_node(
        &mut self,
        id: Uuid,
        parent: Option<Uuid>,
        before: Option<Uuid>,
    ) -> Option<()> {
        self.node(id)?;
        if let Some(p) = parent {
            if !matches!(self.node(p), Some(FavoriteNode::Group { .. })) {
                return None;
            }
            let mut ancestor = Some(p);
            while let Some(a) = ancestor {
                if a == id {
                    return None;
                }
                ancestor = self.parent_of(a);
            }
        }
        if let Some(target) = before {
            if target == id || self.node(target).is_none() || self.parent_of(target) != parent {
                return None;
            }
        }
        let node = self.remove(id)?;
        let items = self.children_mut(parent)?;
        let at = before
            .and_then(|b| items.iter().position(|n| n.id() == b))
            .unwrap_or(items.len());
        items.insert(at, node);
        self.expand_path(parent);
        Some(())
    }

    /// Flatten the removed group's subtree into the ungrouped section, keeping IDs.
    pub fn ungroup(&mut self, id: Uuid) -> Option<()> {
        if !matches!(self.node(id), Some(FavoriteNode::Group { .. })) {
            return None;
        }
        fn flatten(node: FavoriteNode, out: &mut Vec<FavoriteNode>) {
            match node {
                FavoriteNode::Group { children, .. } => {
                    for n in children {
                        flatten(n, out)
                    }
                }
                leaf => out.push(leaf),
            }
        }
        let group = self.remove(id)?;
        flatten(group, &mut self.roots);
        Some(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ConnectionInfo;
    fn group(tree: &mut FavoritesTree, parent: Option<Uuid>, name: &str) -> Uuid {
        let g = FavoriteNode::group(name);
        let id = g.id();
        tree.insert_into(parent, g).unwrap();
        id
    }
    fn leaf(tree: &mut FavoritesTree, parent: Option<Uuid>) -> Uuid {
        let c = ConnectionInfo::mysql_local();
        let id = c.id;
        tree.insert_into(parent, FavoriteNode::connection(c))
            .unwrap();
        id
    }
    #[test]
    fn move_preserves_identity_and_order() {
        let mut t = FavoritesTree::new();
        let g = group(&mut t, None, "dev");
        let a = leaf(&mut t, None);
        let b = leaf(&mut t, Some(g));
        let original = t.node(a).cloned();
        t.move_node(a, Some(g), Some(b)).unwrap();
        assert_eq!(t.all_connections()[0].id, a);
        assert_eq!(t.node(a), original.as_ref());
        t.move_node(a, Some(g), None).unwrap();
        assert_eq!(t.all_connections()[0].id, b);
        t.move_node(a, None, None).unwrap();
        assert_eq!(t.parent_of(a), None);
    }
    #[test]
    fn search_includes_collapsed_and_ungrouped_paths() {
        let mut t = FavoritesTree::new();
        let a = group(&mut t, None, "Production");
        let b = group(&mut t, Some(a), "East");
        let id = leaf(&mut t, Some(b));
        let root = leaf(&mut t, None);
        if let Some(FavoriteNode::Group { expanded, .. }) = t.find_mut(a) {
            *expanded = false;
        }
        let hits = t.search_with_paths("EAST 127.0 prod", "Other");
        assert_eq!(hits.len(), 1);
        assert_eq!(hits[0].0.id, id);
        assert_eq!(hits[0].1, "Production / East");
        assert_eq!(t.search_with_paths("other", "Other")[0].0.id, root);
        assert!(t.search("East invalid-host").is_empty());
    }

    #[test]
    fn reordering_groups_keeps_nested_connections() {
        let mut t = FavoritesTree::new();
        let a = group(&mut t, None, "One");
        let b = group(&mut t, None, "Two");
        let child = leaf(&mut t, Some(b));
        t.move_node(b, None, Some(a)).unwrap();
        assert_eq!(t.roots[0].id(), b);
        assert_eq!(t.parent_of(child), Some(b));
        assert_eq!(t.node(b).unwrap().connection_count(), 1);
    }

    #[test]
    fn invalid_moves_leave_tree_unchanged() {
        let mut t = FavoritesTree::new();
        let a = group(&mut t, None, "a");
        let b = group(&mut t, Some(a), "b");
        let c = leaf(&mut t, None);
        let roots = t.roots.clone();
        assert!(t.move_node(a, Some(b), None).is_none());
        assert!(t.move_node(c, Some(a), Some(a)).is_none());
        assert!(t.move_node(b, Some(c), None).is_none());
        assert_eq!(roots, t.roots);
    }
    #[test]
    fn copies_stay_in_group_and_have_independent_credentials() {
        let mut t = FavoritesTree::new();
        let g = group(&mut t, None, "dev");
        let a = leaf(&mut t, Some(g));
        if let Some(FavoriteNode::Connection { info }) = t.find_mut(a) {
            info.password = Some("test".into());
            info.keychain_id = Some(a.to_string());
        }
        let b = t.duplicate_connection(a).unwrap();
        assert_ne!(a, b);
        assert_eq!(t.parent_of(b), Some(g));
        let c = t.all_connections()[1];
        assert_eq!(c.password, None);
        assert_eq!(c.keychain_id, Some(b.to_string()));
    }
    #[test]
    fn removing_nested_group_keeps_all_connections() {
        let mut t = FavoritesTree::new();
        let a = group(&mut t, None, "a");
        let b = group(&mut t, Some(a), "b");
        let c = leaf(&mut t, Some(b));
        let d = leaf(&mut t, Some(a));
        assert_eq!(t.groups()[1].1, "a / b");
        assert_eq!(t.node(a).unwrap().connection_count(), 2);
        t.ungroup(a).unwrap();
        assert!(t.groups().is_empty());
        assert_eq!(
            t.all_connections().iter().map(|i| i.id).collect::<Vec<_>>(),
            [c, d]
        );
    }
}
