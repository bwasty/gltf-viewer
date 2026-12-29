use std::collections::HashMap;
use std::path::Path;
use std::rc::Rc;

use log::info;

use crate::importdata::ImportData;
use crate::render::animation::{reset_to_rest_pose, Animation};
use crate::render::math::Matrix4;
use crate::render::skin::{compute_joint_matrices, Skin};
use crate::render::texture::Texture;
use crate::render::{Material, Mesh, Node};
use crate::shader::*;

#[derive(Default)]
pub struct Root {
    pub nodes: Vec<Node>,
    pub meshes: Vec<Rc<Mesh>>, // TODO!: use gltf indices; drop Rc?
    pub textures: Vec<Rc<Texture>>,
    pub materials: Vec<Rc<Material>>,
    pub shaders: HashMap<ShaderFlags, Rc<PbrShader>>,

    pub camera_nodes: Vec<usize>, // indices of camera nodes
    pub skins: Vec<Skin>,
    pub animations: Vec<Animation>,
    pub joint_matrices: Vec<Vec<Matrix4>>,
}

impl Root {
    pub fn from_gltf(imp: &ImportData, base_path: &Path) -> Self {
        let mut root = Root::default();
        let nodes = imp
            .doc
            .nodes()
            .map(|g_node| Node::from_gltf(&g_node, &mut root, imp, base_path))
            .collect();
        root.nodes = nodes;
        root.camera_nodes = root
            .nodes
            .iter()
            .filter(|node| node.camera.is_some())
            .map(|node| node.index)
            .collect();
        root.skins = imp
            .doc
            .skins()
            .map(|skin| Skin::from_gltf(&skin, imp))
            .collect();
        root.animations = imp
            .doc
            .animations()
            .map(|anim| Animation::from_gltf(&anim, imp))
            .collect();
        if !root.animations.is_empty() {
            info!(
                "Loaded {} animation(s): {}",
                root.animations.len(),
                root.animations
                    .iter()
                    .map(|anim| anim
                        .name
                        .clone()
                        .unwrap_or_else(|| format!("animation {}", anim.index)))
                    .collect::<Vec<_>>()
                    .join(", ")
            );
        }
        root
    }

    /// Get a mutable reference to a node without borrowing `Self` or `Self::nodes`.
    /// Safe for tree traversal (visiting each node ONCE and NOT keeping a reference)
    /// as long as the gltf is valid, i.e. the scene actually is a tree.
    pub fn unsafe_get_node_mut(&mut self, index: usize) -> &'static mut Node {
        unsafe { &mut *(&mut self.nodes[index] as *mut Node) }
    }

    /// Note: index refers to the vec of camera node indices!
    pub fn get_camera_node(&self, index: usize) -> &Node {
        &self.nodes[self.camera_nodes[index]]
    }

    pub fn apply_animations(&mut self, animation_indices: Option<&[usize]>, time: f32) {
        reset_to_rest_pose(self);
        let Some(indices) = animation_indices else {
            return;
        };
        for index in indices {
            if let Some(animation) = self.animations.get(*index).cloned() {
                animation.apply(self, time);
            }
        }
    }

    pub fn animation_duration(&self, animation_indices: Option<&[usize]>) -> f32 {
        let Some(indices) = animation_indices else {
            return 0.0;
        };
        indices
            .iter()
            .filter_map(|index| self.animations.get(*index).map(|anim| anim.duration))
            .fold(0.0, f32::max)
    }

    pub fn update_joint_matrices(&mut self) {
        let transforms: Vec<Matrix4> = self.nodes.iter().map(|node| node.final_transform).collect();
        self.joint_matrices = self
            .skins
            .iter()
            .map(|skin| compute_joint_matrices(skin, &transforms))
            .collect();
    }
}
