use log::warn;

use crate::importdata::ImportData;
use crate::render::math::*;

/// Maximum joints uploaded to the skinning UBO.
pub const MAX_JOINTS: usize = 256;

#[derive(Clone, Debug)]
pub struct Skin {
    pub joints: Vec<usize>,
    pub inverse_bind_matrices: Vec<Matrix4>,
}

impl Skin {
    pub fn from_gltf(g_skin: &gltf::Skin<'_>, imp: &ImportData) -> Self {
        let joints: Vec<usize> = g_skin.joints().map(|node| node.index()).collect();
        let reader = g_skin.reader(|buffer| Some(&imp.buffers[buffer.index()]));
        let inverse_bind_matrices = if let Some(iter) = reader.read_inverse_bind_matrices() {
            iter.map(matrix_from_gltf).collect()
        } else {
            vec![Matrix4::identity(); joints.len()]
        };

        if inverse_bind_matrices.len() < joints.len() {
            warn!(
                "Skin {} has {} inverse bind matrices for {} joints; padding with identity",
                g_skin.index(),
                inverse_bind_matrices.len(),
                joints.len()
            );
        }

        let mut inverse_bind_matrices = inverse_bind_matrices;
        inverse_bind_matrices.resize(joints.len(), Matrix4::identity());

        if joints.len() > MAX_JOINTS {
            warn!(
                "Skin {} has {} joints; only the first {} will be used",
                g_skin.index(),
                joints.len(),
                MAX_JOINTS
            );
        }

        Skin {
            joints,
            inverse_bind_matrices,
        }
    }
}

fn matrix_from_gltf(m: [[f32; 4]; 4]) -> Matrix4 {
    Matrix4::from(m)
}

/// Joint matrix `M_j * B_j` for each joint, as required by the glTF spec.
/// The transform of the node that instantiates the skinned mesh is ignored.
pub fn compute_joint_matrices(skin: &Skin, node_transforms: &[Matrix4]) -> Vec<Matrix4> {
    skin.joints
        .iter()
        .enumerate()
        .map(|(j, node_index)| {
            let global = node_transforms
                .get(*node_index)
                .copied()
                .unwrap_or_else(Matrix4::identity);
            let ibm = skin
                .inverse_bind_matrices
                .get(j)
                .copied()
                .unwrap_or_else(Matrix4::identity);
            global * ibm
        })
        .collect()
}
