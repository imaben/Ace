//! Sequel Ace Workspace screen: Tab bar, Unified Toolbar, Resizable Tables Sidebar,
//! all 6 Database Views (Structure, Content, Relations, Triggers, Table Info, Query),
//! and the collapsible bottom SQL Query Console.

mod chrome;
mod console_drawer;
mod layout;
mod sidebar;
mod widgets;
mod views;

#[cfg(test)]
mod tests {
    use super::sidebar::should_expand_schema_row;

    #[test]
    fn filter_expands_collapsed_schema_when_objects_match() {
        assert!(should_expand_schema_row(false, true, true));
        assert!(!should_expand_schema_row(false, true, false));
        assert!(!should_expand_schema_row(false, false, true));
        assert!(should_expand_schema_row(true, false, false));
    }
}
