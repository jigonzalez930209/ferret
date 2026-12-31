//! Toolbar, sidebar, folder profile and favorites helpers on [`Settings`].
use crate::group::GroupBy;
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use crate::entry::{Sort, SortKey};
use crate::i18n::tr;

use super::FolderSort;
use super::{MAX_COLUMN, MAX_PANEL_WIDTH, MIN_COLUMN, MIN_PANEL_WIDTH, SECTIONS, Settings, TOOLBAR, ViewMode};

impl Settings {
    /// The toolbar in the user's order: id, name and whether it is shown.
    pub fn toolbar_items(&self) -> Vec<(&'static str, &'static str, bool)> {
        let mut ids: Vec<(&str, &str)> = self
            .toolbar_order
            .iter()
            .filter_map(|id| TOOLBAR.iter().find(|(i, _)| i == id).copied())
            .collect();
        // A name written twice counts once.
        let mut seen = BTreeSet::new();
        ids.retain(|(id, _)| seen.insert(*id));
        for (at, item) in TOOLBAR.into_iter().enumerate() {
            if !ids.contains(&item) {
                ids.insert(at.min(ids.len()), item);
            }
        }
        ids.into_iter()
            .map(|(id, name)| (id, tr(name), self.toolbar_shows(id)))
            .collect()
    }

    /// The sidebar sections in the user's order.
    pub fn sections(&self) -> Vec<&'static str> {
        let mut all: Vec<&str> = Vec::new();
        let mine = self
            .section_order
            .iter()
            .filter_map(|id| SECTIONS.into_iter().find(|s| s == id));
        for id in mine {
            if !all.contains(&id) {
                all.push(id);
            }
        }
        for (at, id) in SECTIONS.into_iter().enumerate() {
            if !all.contains(&id) {
                all.insert(at.min(all.len()), id);
            }
        }
        all
    }

    pub fn move_section(&mut self, id: &str, delta: i32) {
        let mut all = self.sections();
        let Some(from) = all.iter().position(|s| *s == id) else {
            return;
        };
        let to = (from as i32 + delta).clamp(0, all.len() as i32 - 1) as usize;
        let id = all.remove(from);
        all.insert(to, id);
        self.section_order = all.into_iter().map(str::to_owned).collect();
    }

    /// Whether the button a plugin offers for the toolbar is there. Those of Docker are not
    /// until they are switched on: its services are in the menu of the folder.
    pub fn plugin_button_shown(&self, plugin: &str, action: &str) -> bool {
        let chosen = self.plugin_buttons.get(&format!("{plugin}/{action}"));
        chosen.copied().unwrap_or(plugin != "official-docker")
    }

    pub fn set_plugin_button(&mut self, plugin: &str, action: &str, shown: bool) {
        self.plugin_buttons.insert(format!("{plugin}/{action}"), shown);
    }

    fn toolbar_shows(&self, id: &str) -> bool {
        match id {
            "navigation" => self.toolbar.navigation,
            "filter" => self.toolbar.filter,
            "view_switcher" => self.toolbar.view_switcher,
            "previewer" => self.toolbar.previewer,
            "terminal" => self.toolbar.terminal,
            "new_folder" => self.toolbar.new_folder,
            "path" => true,
            "new" | "plugins" => !self.toolbar_extra.contains(&format!("-{id}")),
            _ => self.toolbar_extra.contains(id),
        }
    }

    pub fn set_toolbar_item(&mut self, id: &str, shown: bool) {
        let tb = &mut self.toolbar;
        match id {
            "navigation" => tb.navigation = shown,
            "filter" => tb.filter = shown,
            "view_switcher" => tb.view_switcher = shown,
            "previewer" => tb.previewer = shown,
            "terminal" => tb.terminal = shown,
            "new_folder" => tb.new_folder = shown,
            "path" => {}
            "new" | "plugins" if shown => {
                self.toolbar_extra.remove(&format!("-{id}"));
            }
            "new" | "plugins" => {
                self.toolbar_extra.insert(format!("-{id}"));
            }
            _ if shown => {
                self.toolbar_extra.insert(id.to_owned());
            }
            _ => {
                self.toolbar_extra.remove(id);
            }
        }
    }

    /// Puts the item at `from` where the one at `to` is.
    pub fn move_toolbar_item(&mut self, from: usize, to: usize) {
        let mut ids: Vec<String> = self.toolbar_items().iter().map(|i| i.0.to_owned()).collect();
        if from < ids.len() && to < ids.len() {
            let id = ids.remove(from);
            ids.insert(to, id);
            self.toolbar_order = ids;
        }
    }

    /// The text scale factor, held to what crisol supports.
    pub fn text_scale(&self) -> f32 {
        (f32::from(self.text_size) / 100.0).clamp(0.75, 1.5)
    }

    /// The interface zoom factor, held to the offered range.
    pub fn ui_zoom(&self) -> f32 {
        (f32::from(self.ui_scale) / 100.0).clamp(0.75, 2.0)
    }

    /// The order of `dir`: its own, or the one used everywhere.
    pub fn sort_for(&self, dir: Option<&Path>) -> Sort {
        let own = dir.and_then(|d| self.folder_sorts.get(&*d.to_string_lossy()));
        Sort {
            key: own.map_or(self.sort_key, |o| o.key),
            dir: own.map_or(self.sort_dir, |o| o.dir),
            folders_first: self.folders_first,
        }
    }

    /// The folder remembers something of its own: view, order or column widths.
    pub fn has_profile(&self, dir: &Path) -> bool {
        let key = dir.to_string_lossy();
        self.folder_views.contains_key(&*key)
            || self.folder_sorts.contains_key(&*key)
            || self.folder_groups.contains_key(&*key)
            || self.folder_columns.contains_key(&*key)
    }

    pub fn forget_folder(&mut self, dir: &Path) {
        let key = dir.to_string_lossy();
        self.folder_views.remove(&*key);
        self.folder_view_inherit.remove(&*key);
        self.folder_sorts.remove(&*key);
        self.folder_groups.remove(&*key);
        self.folder_columns.remove(&*key);
    }

    pub fn view_for(&self, dir: &Path) -> ViewMode {
        let key = |p: &Path| p.to_string_lossy().into_owned();
        let own = self.folder_views.get(&key(dir)).copied();
        // The nearest ancestor that applies its view to its subfolders.
        let inherited = || {
            dir.ancestors().skip(1).find_map(|a| {
                let k = key(a);
                self.folder_view_inherit
                    .contains(&k)
                    .then(|| self.folder_views.get(&k).copied())
                    .flatten()
            })
        };
        // The map is only of the folder it was chosen in.
        own.unwrap_or_else(|| {
            let view = inherited().unwrap_or(self.view);
            if view == ViewMode::Map { ViewMode::List } else { view }
        })
    }

    /// Whether `dir` was left in a view of its own.
    pub fn has_own_view(&self, dir: &Path) -> bool {
        self.folder_views.contains_key(&*dir.to_string_lossy())
    }

    /// Remembers the view `dir` is left in, if it is not the one it would have anyway.
    pub fn set_view(&mut self, dir: &Path, view: ViewMode) {
        let key = dir.to_string_lossy().into_owned();
        self.folder_views.remove(&key);
        if self.folder_view_inherit.contains(&key) || self.view_for(dir) != view {
            self.folder_views.insert(key, view);
        }
    }

    /// Remembers the order of `dir`, if it is not the general one. A folder that was told to
    /// keep its own order and widths keeps it whatever it is.
    pub fn set_sort(&mut self, dir: &Path, order: FolderSort) {
        let key = dir.to_string_lossy().into_owned();
        let general = FolderSort {
            key: self.sort_key,
            dir: self.sort_dir,
        };
        if order == general && !self.folder_columns.contains_key(&key) {
            self.folder_sorts.remove(&key);
        } else {
            self.folder_sorts.insert(key, order);
        }
    }

    /// Nothing is ordered by `gone` any more, in general or in a folder. Says if something was.
    pub fn forget_order_by(&mut self, gone: SortKey) -> bool {
        let mut was = self.sort_key == gone;
        if was {
            self.sort_key = SortKey::Name;
        }
        let (general, way) = (self.sort_key, self.sort_dir);
        let columns = &self.folder_columns;
        self.folder_sorts.retain(|folder, order| {
            if order.key != gone {
                return true;
            }
            was = true;
            order.key = general;
            order.dir != way || columns.contains_key(folder)
        });
        was
    }

    /// How the files of `dir` are grouped: its own way, or the general one.
    pub fn group_for(&self, dir: Option<&Path>) -> GroupBy {
        let own = dir.and_then(|d| self.folder_groups.get(&*d.to_string_lossy()));
        own.copied().unwrap_or(self.group_by)
    }

    pub fn set_group(&mut self, dir: &Path, by: GroupBy) {
        let key = dir.to_string_lossy().into_owned();
        if by == self.group_by {
            self.folder_groups.remove(&key);
        } else {
            self.folder_groups.insert(key, by);
        }
    }

    /// Makes `dir`'s current view apply to all its subfolders without a view of their own.
    pub fn apply_view_to_subfolders(&mut self, dir: &Path, view: ViewMode) {
        let key = dir.to_string_lossy().into_owned();
        self.folder_views.insert(key.clone(), view);
        self.folder_view_inherit.insert(key);
    }

    /// Widths of the list's Size and Modified columns, held to their limits.
    pub fn list_widths(&self) -> [f32; 2] {
        let [size, modified] = self.list_columns;
        [
            f32::from(size).clamp(MIN_COLUMN, MAX_COLUMN),
            f32::from(modified).clamp(MIN_COLUMN, MAX_COLUMN),
        ]
    }

    /// Sidebar width clamped to sensible bounds.
    pub fn sidebar_width_f32(&self) -> f32 {
        f32::from(self.sidebar_width).clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH)
    }

    /// Preview panel width clamped to sensible bounds.
    pub fn preview_width_f32(&self) -> f32 {
        f32::from(self.preview_width).clamp(MIN_PANEL_WIDTH, MAX_PANEL_WIDTH)
    }

    pub fn is_favorite(&self, path: &Path) -> bool {
        self.favorites.iter().any(|p| p == path)
    }

    pub fn toggle_favorite(&mut self, path: &Path) {
        if let Some(i) = self.favorites.iter().position(|p| p == path) {
            self.favorites.remove(i);
        } else {
            self.favorites.push(path.to_path_buf());
        }
    }

    pub fn is_pinned_place(&self, path: &Path) -> bool {
        self.pinned_places.iter().any(|p| p == path)
    }

    pub fn toggle_pinned_place(&mut self, path: &Path) {
        if let Some(i) = self.pinned_places.iter().position(|p| p == path) {
            self.pinned_places.remove(i);
            self.places_order.retain(|p| p != path);
        } else {
            self.pinned_places.push(path.to_path_buf());
            if !self.places_order.is_empty() && !self.places_order.iter().any(|p| p == path) {
                self.places_order.push(path.to_path_buf());
            }
        }
    }

    /// Returns the unified sidebar Places order (built-in XDG places + user-pinned
    /// folders), respecting `self.places_order` and appending any new entries at the end.
    pub fn ordered_place_paths(&self, default_places: &[PathBuf]) -> Vec<PathBuf> {
        let mut visible: Vec<PathBuf> = Vec::with_capacity(default_places.len() + self.pinned_places.len());
        for p in default_places.iter().chain(self.pinned_places.iter()) {
            if !visible.iter().any(|v| v == p) {
                visible.push(p.clone());
            }
        }
        let mut out: Vec<PathBuf> = Vec::with_capacity(visible.len());
        for p in &self.places_order {
            if visible.iter().any(|v| v == p) && !out.iter().any(|o| o == p) {
                out.push(p.clone());
            }
        }
        for p in visible {
            if !out.iter().any(|o| o == &p) {
                out.push(p);
            }
        }
        out
    }

    pub fn shift_place(&mut self, default_places: &[PathBuf], path: &Path, delta: isize) -> bool {
        self.places_order = self.ordered_place_paths(default_places);
        shift_path(&mut self.places_order, path, delta)
    }

    pub fn reorder_place(&mut self, default_places: &[PathBuf], path: &Path, target: &Path, after: bool) -> bool {
        self.places_order = self.ordered_place_paths(default_places);
        reorder_path(&mut self.places_order, path, target, after)
    }

    pub fn shift_pinned_place(&mut self, path: &Path, delta: isize) -> bool {
        shift_path(&mut self.pinned_places, path, delta)
    }

    pub fn reorder_pinned_place(&mut self, path: &Path, target: &Path, after: bool) -> bool {
        reorder_path(&mut self.pinned_places, path, target, after)
    }

    pub fn shift_favorite(&mut self, path: &Path, delta: isize) -> bool {
        shift_path(&mut self.favorites, path, delta)
    }

    pub fn reorder_favorite(&mut self, path: &Path, target: &Path, after: bool) -> bool {
        reorder_path(&mut self.favorites, path, target, after)
    }
}

fn shift_path(list: &mut Vec<PathBuf>, path: &Path, delta: isize) -> bool {
    let Some(idx) = list.iter().position(|p| p == path) else {
        return false;
    };
    let max = list.len().saturating_sub(1);
    let new_idx = idx.saturating_add_signed(delta).min(max);
    if new_idx == idx {
        return false;
    }
    let item = list.remove(idx);
    list.insert(new_idx, item);
    true
}

fn reorder_path(list: &mut Vec<PathBuf>, path: &Path, target: &Path, after: bool) -> bool {
    if path == target {
        return false;
    }
    let Some(from) = list.iter().position(|p| p == path) else {
        return false;
    };
    let item = list.remove(from);
    let Some(to) = list.iter().position(|p| p == target) else {
        list.insert(from, item);
        return false;
    };
    let insert_at = if after { to + 1 } else { to }.min(list.len());
    list.insert(insert_at, item);
    insert_at != from
}

#[cfg(test)]
mod button_tests {
    use super::*;

    #[test]
    fn docker_is_off_the_toolbar_until_switched_on() {
        let mut s = Settings::default();
        assert!(!s.plugin_button_shown("official-docker", "state"));
        assert!(s.plugin_button_shown("official-git", "history"));
        s.set_plugin_button("official-docker", "state", true);
        assert!(s.plugin_button_shown("official-docker", "state"));
    }
}
