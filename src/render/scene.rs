use gltf;

use collision::{Aabb, Union};

use crate::controls::CameraParams;
use crate::render::math::*;
use crate::render::Root;

pub struct Scene {
    #[allow(dead_code)]
    pub name: Option<String>,
    pub nodes: Vec<usize>,
    pub bounds: Aabb3,
}

impl Default for Scene {
    fn default() -> Self {
        Self {
            name: None,
            nodes: vec![],
            bounds: Aabb3::zero(),
        }
    }
}

impl Scene {
    pub fn from_gltf(g_scene: &gltf::Scene<'_>, root: &mut Root) -> Scene {
        let mut scene = Scene {
            name: g_scene.name().map(|s| s.to_owned()),
            ..Default::default()
        };
        scene.nodes = g_scene.nodes().map(|g_node| g_node.index()).collect();
        scene.update_transforms(root);
        scene
    }

    pub fn update_transforms(&mut self, root: &mut Root) {
        self.bounds = Aabb3::zero();
        let root_transform = Matrix4::identity();
        for node_id in &self.nodes {
            let node = root.unsafe_get_node_mut(*node_id);
            node.update_transform(root, &root_transform);
        }
        root.update_joint_matrices();
        for node_id in &self.nodes {
            let node = root.unsafe_get_node_mut(*node_id);
            node.update_bounds(root);
            self.bounds = self.bounds.union(&node.bounds);
        }
    }

    // TODO: flatten draw call hierarchy (global Vec<Primitive>?)
    pub fn draw(&mut self, root: &mut Root, cam_params: &CameraParams) {
        // TODO!: for correct alpha blending, sort by material alpha mode and
        // render opaque objects first.
        for node_id in &self.nodes {
            let node = root.unsafe_get_node_mut(*node_id);
            node.draw(root, cam_params);
        }
    }
}
