// use std::rc::Rc;
use std::path::Path;

use collision::{Aabb, Aabb3, Union};

use gltf;

use crate::importdata::ImportData;
use crate::render::math::*;
use crate::render::{Primitive, Root};

pub struct Mesh {
    pub index: usize, // glTF index
    pub primitives: Vec<Primitive>,
    pub weights: Vec<f32>,
    #[allow(dead_code)]
    pub name: Option<String>,

    pub bounds: Aabb3<f32>,
}

impl Mesh {
    pub fn from_gltf(g_mesh: &gltf::Mesh<'_>, root: &mut Root, imp: &ImportData, base_path: &Path) -> Mesh {
        let primitives: Vec<Primitive> = g_mesh
            .primitives()
            .enumerate()
            .map(|(i, g_prim)| Primitive::from_gltf(&g_prim, i, g_mesh.index(), root, imp, base_path))
            .collect();

        let bounds = primitives
            .iter()
            .fold(Aabb3::zero(), |bounds, prim| prim.bounds.union(&bounds));

        Mesh {
            index: g_mesh.index(),
            primitives,
            weights: g_mesh.weights().map(|w| w.to_vec()).unwrap_or_default(),
            name: g_mesh.name().map(|s| s.into()),
            bounds,
        }
    }

    pub fn draw(
        &self,
        model_matrix: &Matrix4,
        mvp_matrix: &Matrix4,
        camera_position: &Vector3,
        morph_weights: &[f32],
        joint_matrices: Option<&[Matrix4]>,
    ) {
        for primitive in &self.primitives {
            unsafe {
                primitive.draw(
                    model_matrix,
                    mvp_matrix,
                    camera_position,
                    morph_weights,
                    joint_matrices,
                )
            }
        }
    }
}
