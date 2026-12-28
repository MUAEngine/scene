// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Maifee Ul Asad
//
// Author: Maifee Ul Asad

//! The hierarchy.

use mua_math::Mat4;

use crate::transform::Transform;

/// A handle to a node.
///
/// Generational, like every other handle in the engine: removing a node bumps
/// its slot's generation, so a stale id resolves to `None` rather than
/// silently addressing whoever reused the slot.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId {
    pub(crate) index: u32,
    pub(crate) generation: u32,
}

impl NodeId {
    /// A handle that never resolves.
    pub const NONE: Self = Self { index: u32::MAX, generation: 0 };

    /// `true` for [`NodeId::NONE`].
    #[must_use]
    pub const fn is_none(self) -> bool {
        self.index == u32::MAX
    }
}

/// One node of the hierarchy.
#[derive(Clone, Debug, PartialEq)]
pub struct Node {
    /// Name, for lookup and for the editor's outliner.
    pub name: String,
    /// Transform relative to the parent.
    pub local: Transform,
    /// Whether this node and its descendants are drawn.
    ///
    /// Hiding a parent hides everything under it, which is what a person means
    /// by hiding a thing.
    pub visible: bool,
    /// Meshes this node draws, as indices into whatever mesh table the caller
    /// is using — [`crate::ImportedScene`] supplies one.
    pub meshes: Vec<usize>,
    pub(crate) parent: Option<NodeId>,
    pub(crate) children: Vec<NodeId>,
}

impl Node {
    /// The parent, or `None` for a root.
    #[must_use]
    pub const fn parent(&self) -> Option<NodeId> {
        self.parent
    }

    /// The children, in insertion order.
    #[must_use]
    pub fn children(&self) -> &[NodeId] {
        &self.children
    }
}

#[derive(Debug)]
struct Slot {
    node: Option<Node>,
    generation: u32,
}

/// A tree of nodes.
///
/// Stored as a slot array with parent and child indices rather than
/// `Box<Node>` children: it keeps nodes contiguous, makes handles cheap and
/// `Copy`, and makes removal a bookkeeping change rather than a cascade of
/// drops.
#[derive(Debug)]
pub struct Scene {
    slots: Vec<Slot>,
    free: Vec<u32>,
    roots: Vec<NodeId>,
    len: usize,
}

impl Default for Scene {
    fn default() -> Self {
        Self::new()
    }
}

impl Scene {
    /// An empty scene.
    #[must_use]
    pub fn new() -> Self {
        Self { slots: Vec::new(), free: Vec::new(), roots: Vec::new(), len: 0 }
    }

    /// How many nodes are alive.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.len
    }

    /// `true` when there are none.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// The roots, in insertion order.
    #[must_use]
    pub fn roots(&self) -> &[NodeId] {
        &self.roots
    }

    /// Adds a node with no parent.
    pub fn add_root(&mut self, name: &str, local: Transform) -> NodeId {
        let id = self.push(Node {
            name: name.to_owned(),
            local,
            visible: true,
            meshes: Vec::new(),
            parent: None,
            children: Vec::new(),
        });
        self.roots.push(id);
        id
    }

    /// Adds a node under `parent`, or `None` if the parent is not alive.
    pub fn add_child(&mut self, parent: NodeId, name: &str, local: Transform) -> Option<NodeId> {
        self.node(parent)?;
        let id = self.push(Node {
            name: name.to_owned(),
            local,
            visible: true,
            meshes: Vec::new(),
            parent: Some(parent),
            children: Vec::new(),
        });
        self.node_mut_raw(parent)?.children.push(id);
        Some(id)
    }

    fn push(&mut self, node: Node) -> NodeId {
        self.len += 1;
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.node = Some(node);
            return NodeId { index, generation: slot.generation };
        }
        let index = u32::try_from(self.slots.len()).unwrap_or(u32::MAX);
        self.slots.push(Slot { node: Some(node), generation: 0 });
        NodeId { index, generation: 0 }
    }

    /// Borrows a node.
    #[must_use]
    pub fn node(&self, id: NodeId) -> Option<&Node> {
        let slot = self.slots.get(id.index as usize)?;
        if slot.generation == id.generation {
            slot.node.as_ref()
        } else {
            None
        }
    }

    /// Mutably borrows a node.
    pub fn node_mut(&mut self, id: NodeId) -> Option<&mut Node> {
        self.node_mut_raw(id)
    }

    fn node_mut_raw(&mut self, id: NodeId) -> Option<&mut Node> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if slot.generation == id.generation {
            slot.node.as_mut()
        } else {
            None
        }
    }

    /// The first node with this name, in depth-first order.
    ///
    /// Names are not unique and are not meant to be — this is for an editor's
    /// search box and for test fixtures, not for addressing.
    #[must_use]
    pub fn find(&self, name: &str) -> Option<NodeId> {
        self.iter_depth_first().find(|id| self.node(*id).is_some_and(|n| n.name == name))
    }

    /// Removes a node and everything under it.
    ///
    /// Returns how many nodes went. Removing a subtree rather than orphaning
    /// it is the only answer that cannot leave a node whose parent is gone.
    pub fn remove(&mut self, id: NodeId) -> usize {
        let Some(node) = self.node(id) else {
            return 0;
        };
        let parent = node.parent;
        let mut doomed = Vec::new();
        self.collect_subtree(id, &mut doomed);

        for victim in &doomed {
            if let Some(slot) = self.slots.get_mut(victim.index as usize) {
                if slot.generation == victim.generation {
                    slot.node = None;
                    // Bumping the generation is what makes a stale handle
                    // detectable rather than addressing the next node to use
                    // this slot.
                    slot.generation = slot.generation.wrapping_add(1);
                    self.free.push(victim.index);
                    self.len -= 1;
                }
            }
        }

        match parent {
            Some(parent) => {
                if let Some(node) = self.node_mut_raw(parent) {
                    node.children.retain(|child| *child != id);
                }
            }
            None => self.roots.retain(|root| *root != id),
        }
        doomed.len()
    }

    fn collect_subtree(&self, id: NodeId, out: &mut Vec<NodeId>) {
        let Some(node) = self.node(id) else {
            return;
        };
        out.push(id);
        for child in node.children.clone() {
            self.collect_subtree(child, out);
        }
    }

    /// Moves a node under a new parent, or to the roots when `parent` is
    /// `None`.
    ///
    /// Refuses to make a node its own ancestor. A cycle here is not a wrong
    /// picture — it is an infinite walk in every pass that touches the scene,
    /// and the editor's drag-and-drop will try it on the first day.
    ///
    /// # Errors
    ///
    /// Returns `false` when either node is not alive, or when the move would
    /// create a cycle.
    pub fn reparent(&mut self, id: NodeId, parent: Option<NodeId>) -> bool {
        if self.node(id).is_none() {
            return false;
        }
        if let Some(parent) = parent {
            if self.node(parent).is_none() {
                return false;
            }
            if parent == id || self.is_ancestor(id, parent) {
                return false;
            }
        }

        let old = self.node(id).and_then(Node::parent);
        match old {
            Some(old) => {
                if let Some(node) = self.node_mut_raw(old) {
                    node.children.retain(|child| *child != id);
                }
            }
            None => self.roots.retain(|root| *root != id),
        }

        if let Some(node) = self.node_mut_raw(id) {
            node.parent = parent;
        }
        match parent {
            Some(parent) => {
                if let Some(node) = self.node_mut_raw(parent) {
                    node.children.push(id);
                }
            }
            None => self.roots.push(id),
        }
        true
    }

    /// `true` when `ancestor` is above `descendant`.
    #[must_use]
    pub fn is_ancestor(&self, ancestor: NodeId, descendant: NodeId) -> bool {
        let mut current = self.node(descendant).and_then(Node::parent);
        let mut guard = 0;
        while let Some(id) = current {
            if id == ancestor {
                return true;
            }
            guard += 1;
            if guard > self.slots.len() {
                // Only reachable if a cycle got in despite `reparent`. Stopping
                // beats looping.
                return false;
            }
            current = self.node(id).and_then(Node::parent);
        }
        false
    }

    /// The world matrix of a node, composed from its chain of parents.
    ///
    /// `None` when the node is not alive. This walks up every call; the
    /// per-frame path is [`crate::SceneIr`], which computes every world matrix
    /// in one downward pass instead.
    #[must_use]
    pub fn world_matrix(&self, id: NodeId) -> Option<Mat4> {
        let mut chain = Vec::new();
        let mut current = Some(id);
        let mut guard = 0;
        while let Some(node_id) = current {
            guard += 1;
            if guard > self.slots.len() + 1 {
                return None;
            }
            let node = self.node(node_id)?;
            chain.push(node.local.matrix());
            current = node.parent;
        }
        Some(chain.iter().rev().fold(Mat4::IDENTITY, |acc, local| acc.mul_mat4(local)))
    }

    /// `true` when this node and every ancestor is visible.
    #[must_use]
    pub fn is_visible(&self, id: NodeId) -> bool {
        let mut current = Some(id);
        let mut guard = 0;
        while let Some(node_id) = current {
            guard += 1;
            if guard > self.slots.len() + 1 {
                return false;
            }
            let Some(node) = self.node(node_id) else {
                return false;
            };
            if !node.visible {
                return false;
            }
            current = node.parent;
        }
        true
    }

    /// How many slots the scene has, live or not.
    ///
    /// For sizing a scratch array indexed by slot, which is how the lowering
    /// pass avoids a map.
    #[must_use]
    pub fn slot_count(&self) -> usize {
        self.slots.len()
    }

    /// Every live node, in depth-first order from the roots.
    ///
    /// Deterministic, because everything built from a scene walk has to be
    /// (NFR-06) — and because an editor's outliner that reorders itself between
    /// frames is unusable.
    pub fn iter_depth_first(&self) -> impl Iterator<Item = NodeId> + '_ {
        let mut out = Vec::with_capacity(self.len);
        let mut stack: Vec<NodeId> = self.roots.iter().copied().rev().collect();
        let mut guard = 0;
        while let Some(id) = stack.pop() {
            guard += 1;
            if guard > self.slots.len() + 1 {
                break;
            }
            if let Some(node) = self.node(id) {
                out.push(id);
                stack.extend(node.children.iter().copied().rev());
            }
        }
        out.into_iter()
    }
}
