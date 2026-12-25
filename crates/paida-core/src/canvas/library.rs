//! Presentation order, recoverable removal and project-wide media lookup.
//! The graph in the active page remains the sole target of ordinary edits.
use super::*;

impl Board {
    fn page(&self, id: Id) -> Option<&Canvas> {
        if id == self.current.id {
            Some(&self.current)
        } else {
            self.parked.get(&id)
        }
    }

    pub(super) fn ordered_pages(&self) -> impl DoubleEndedIterator<Item = &Canvas> {
        self.page_order
            .iter()
            .map(|&id| self.page(id).expect("indexed canvas"))
    }

    pub(crate) fn require_live_page(&self, id: Id) -> Result<(), String> {
        self.page(id)
            .filter(|p| !p.removed)
            .map(|_| ())
            .ok_or_else(|| "当前项目中没有这张画布".into())
    }

    pub fn has_multiple_canvases(&self) -> bool {
        self.parked.values().any(|p| !p.removed)
    }

    fn list(&self, removed: bool) -> Vec<CanvasInfo> {
        self.ordered_pages()
            .filter(|p| p.removed == removed)
            .map(|p| CanvasInfo {
                id: p.id,
                name: p.name.clone(),
                node_count: p.nodes.len(),
                active: p.id == self.current.id,
                pinned: p.pinned,
            })
            .collect()
    }

    pub fn canvas_pages(&self) -> Vec<CanvasInfo> {
        self.list(false)
    }

    pub fn deleted_canvases(&self) -> Vec<CanvasInfo> {
        self.list(true)
    }

    pub fn canvas_name(&self, id: Id) -> Option<&str> {
        self.page(id)
            .filter(|p| !p.removed)
            .map(|p| p.name.as_str())
    }

    pub fn project_nodes(&self) -> impl DoubleEndedIterator<Item = &Node> {
        self.ordered_pages()
            .filter(|p| !p.removed)
            .flat_map(|p| p.nodes.values().rev())
    }

    pub fn project_groups(&self) -> impl Iterator<Item = &Group> {
        self.ordered_pages()
            .filter(|p| !p.removed)
            .flat_map(|p| p.groups.values())
    }

    pub fn source_name(&self, node: Id) -> Option<&str> {
        self.canvas_for_node(node)
            .and_then(|id| self.canvas_name(id))
    }

    pub fn canvas_for_node(&self, node: Id) -> Option<Id> {
        self.ordered_pages()
            .find(|p| !p.removed && p.nodes.contains_key(&node))
            .map(|p| p.id)
    }

    pub fn project_node(&self, id: Id) -> Option<&Node> {
        self.ordered_pages()
            .filter(|p| !p.removed)
            .find_map(|p| p.nodes.get(&id))
    }

    pub(crate) fn pin_page(&mut self, id: Id, pinned: bool) -> Result<bool, String> {
        self.require_live_page(id)?;
        let page = if self.current.id == id {
            &mut self.current
        } else {
            self.parked.get_mut(&id).expect("live canvas")
        };
        if page.pinned == pinned {
            return Ok(false);
        }
        page.pinned = pinned;
        self.page_order.retain(|&v| v != id);
        let dest = if pinned {
            0
        } else {
            self.ordered_pages().take_while(|p| p.pinned).count()
        };
        self.page_order.insert(dest, id);
        Ok(true)
    }

    pub(crate) fn move_page(&mut self, id: Id, target: Id, after: bool) -> Result<bool, String> {
        self.require_live_page(id)?;
        self.require_live_page(target)?;
        if id == target {
            return Err("请选择其他画布作为排序目标".into());
        }
        if self.page(id).map(|p| p.pinned) != self.page(target).map(|p| p.pinned) {
            return Err("只能在同一置顶分区内排序".into());
        }
        let from = self
            .page_order
            .iter()
            .position(|&v| v == id)
            .expect("live source");
        let to = self
            .page_order
            .iter()
            .position(|&v| v == target)
            .expect("live target");
        let into = to + usize::from(after) - usize::from(from < to);
        if from == into {
            return Ok(false);
        }
        self.page_order.remove(from);
        self.page_order.insert(into, id);
        Ok(true)
    }

    // Keep archived graphs in the same atomic save so their IDs, asset
    // paths and pending conversation references cannot be recycled.
    pub(crate) fn set_removed(&mut self, id: Id, removed: bool) -> Result<(), String> {
        let page = self
            .parked
            .get_mut(&id)
            .filter(|p| p.removed != removed)
            .ok_or("未找到可操作的画布")?;
        page.removed = removed;
        if page.pinned {
            page.pinned = false;
            self.page_order.retain(|&v| v != id);
            self.page_order.push(id);
        }
        Ok(())
    }

    /// Cut membership is explicit. A take is resolved through its video node
    /// so swapping the chosen version never creates a second clip.
    pub fn cut_nodes(&self) -> Vec<&Node> {
        self.cut
            .iter()
            .filter_map(|&id| self.project_node(id))
            .collect()
    }

    pub fn cut_ids(&self) -> Vec<Id> {
        self.cut_nodes().iter().map(|n| n.id).collect()
    }

    // Graph deletions can still be undone. Omit their orphaned references
    // on disk, while retaining the edit decisions of recoverable canvases.
    pub(super) fn stored_cut(&self) -> Vec<Id> {
        self.cut
            .iter()
            .copied()
            .filter(|id| self.ordered_pages().any(|p| p.nodes.contains_key(id)))
            .collect()
    }

    pub(crate) fn validate_cut(&self, order: &[Id], archived: bool) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for &id in order {
            let node = self
                .ordered_pages()
                .filter(|p| archived || !p.removed)
                .find_map(|p| p.nodes.get(&id))
                .ok_or("所选视频不在项目中")?;
            if node.kind != Kind::Video || !ids.insert(id) {
                return Err("剪辑序列仅接受不重复的视频节点".into());
            }
        }
        Ok(())
    }
}
