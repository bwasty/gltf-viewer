use gltf::animation::util::ReadOutputs;
use gltf::animation::{Interpolation, Property};
use log::warn;

use crate::importdata::ImportData;
use crate::render::math::*;
use crate::render::Root;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InterpolationMode {
    Step,
    Linear,
    CubicSpline,
}

impl From<Interpolation> for InterpolationMode {
    fn from(value: Interpolation) -> Self {
        match value {
            Interpolation::Step => InterpolationMode::Step,
            Interpolation::Linear => InterpolationMode::Linear,
            Interpolation::CubicSpline => InterpolationMode::CubicSpline,
        }
    }
}

#[derive(Clone, Debug)]
pub enum ChannelOutputs {
    Translations(Vec<[f32; 3]>),
    Rotations(Vec<[f32; 4]>),
    Scales(Vec<[f32; 3]>),
    Weights(Vec<f32>),
}

#[derive(Clone, Debug)]
pub struct Channel {
    pub node: usize,
    pub property: Property,
    pub interpolation: InterpolationMode,
    pub inputs: Vec<f32>,
    pub outputs: ChannelOutputs,
    pub weight_count: usize,
}

#[derive(Clone, Debug)]
pub struct Animation {
    pub index: usize,
    pub name: Option<String>,
    pub channels: Vec<Channel>,
    pub duration: f32,
}

impl Animation {
    pub fn from_gltf(g_anim: &gltf::Animation<'_>, imp: &ImportData) -> Self {
        let buffers = &imp.buffers;
        let mut channels = Vec::new();
        let mut duration = 0.0f32;

        for g_channel in g_anim.channels() {
            let target = g_channel.target();
            let node_index = target.node().index();
            let property = target.property();
            let interpolation = InterpolationMode::from(g_channel.sampler().interpolation());
            let reader = g_channel.reader(|buffer| Some(&buffers[buffer.index()]));

            let inputs: Vec<f32> = match reader.read_inputs() {
                Some(iter) => iter.collect(),
                None => {
                    warn!("Skipping animation channel with missing input accessor");
                    continue;
                }
            };
            if let Some(last) = inputs.last() {
                duration = duration.max(*last);
            }

            let outputs = match reader.read_outputs() {
                Some(ReadOutputs::Translations(iter)) => ChannelOutputs::Translations(iter.collect()),
                Some(ReadOutputs::Scales(iter)) => ChannelOutputs::Scales(iter.collect()),
                Some(ReadOutputs::Rotations(rotations)) => ChannelOutputs::Rotations(rotations.into_f32().collect()),
                Some(ReadOutputs::MorphTargetWeights(weights)) => ChannelOutputs::Weights(weights.into_f32().collect()),
                None => {
                    warn!("Skipping animation channel with missing output accessor");
                    continue;
                }
            };

            let weight_count = if property == Property::MorphTargetWeights {
                morph_target_count(&target.node())
            } else {
                0
            };

            channels.push(Channel {
                node: node_index,
                property,
                interpolation,
                inputs,
                outputs,
                weight_count,
            });
        }

        Animation {
            index: g_anim.index(),
            name: g_anim.name().map(|s| s.to_owned()),
            channels,
            duration,
        }
    }

    pub fn apply(&self, root: &mut Root, time: f32) {
        let time = if self.duration > 0.0 {
            time.clamp(0.0, self.duration)
        } else {
            0.0
        };

        for channel in &self.channels {
            if channel.node >= root.nodes.len() || channel.inputs.is_empty() {
                continue;
            }
            match (&channel.outputs, channel.property) {
                (ChannelOutputs::Translations(values), Property::Translation) => {
                    if let Some(v) = sample_vec3(channel, values, time) {
                        root.nodes[channel.node].translation = v;
                    }
                }
                (ChannelOutputs::Scales(values), Property::Scale) => {
                    if let Some(v) = sample_vec3(channel, values, time) {
                        root.nodes[channel.node].scale = v;
                    }
                }
                (ChannelOutputs::Rotations(values), Property::Rotation) => {
                    if let Some(q) = sample_rotation(channel, values, time) {
                        root.nodes[channel.node].rotation = q;
                    }
                }
                (ChannelOutputs::Weights(values), Property::MorphTargetWeights) => {
                    if let Some(weights) = sample_weights(channel, values, time) {
                        root.nodes[channel.node].weights = weights;
                    }
                }
                _ => {}
            }
        }
    }
}

fn morph_target_count(node: &gltf::Node<'_>) -> usize {
    node.mesh()
        .and_then(|mesh| {
            mesh.primitives()
                .map(|prim| prim.morph_targets().len())
                .max()
        })
        .unwrap_or(0)
}

fn keyframe_pair(inputs: &[f32], time: f32) -> (usize, usize, f32) {
    if inputs.len() == 1 || time <= inputs[0] {
        return (0, 0, 0.0);
    }
    let last = inputs.len() - 1;
    if time >= inputs[last] {
        return (last, last, 0.0);
    }
    let mut k = 0;
    while k + 1 < inputs.len() && inputs[k + 1] < time {
        k += 1;
    }
    if (inputs[k] - time).abs() <= f32::EPSILON {
        return (k, k, 0.0);
    }
    let td = inputs[k + 1] - inputs[k];
    let t = if td > 0.0 {
        (time - inputs[k]) / td
    } else {
        0.0
    };
    (k, k + 1, t)
}

fn cubic_index(interpolation: InterpolationMode, key: usize, stride: usize) -> usize {
    match interpolation {
        InterpolationMode::CubicSpline => key * 3 * stride + stride,
        _ => key * stride,
    }
}

fn sample_vec3(channel: &Channel, values: &[[f32; 3]], time: f32) -> Option<Vector3> {
    let (k0, k1, t) = keyframe_pair(&channel.inputs, time);
    let i0 = cubic_index(channel.interpolation, k0, 1);
    let v0 = Vector3::from(values.get(i0).copied()?);
    if k0 == k1 || channel.interpolation == InterpolationMode::Step {
        return Some(v0);
    }
    let i1 = cubic_index(channel.interpolation, k1, 1);
    let v1 = Vector3::from(values.get(i1).copied()?);
    if channel.interpolation == InterpolationMode::Linear {
        return Some(v0.lerp(v1, t));
    }
    let td = channel.inputs[k1] - channel.inputs[k0];
    let out0 = Vector3::from(*values.get(k0 * 3 + 2)?);
    let in1 = Vector3::from(*values.get(k1 * 3)?);
    Some(cubic_hermite_vec3(v0, out0, v1, in1, t, td))
}

fn sample_rotation(channel: &Channel, values: &[[f32; 4]], time: f32) -> Option<Quaternion> {
    let (k0, k1, t) = keyframe_pair(&channel.inputs, time);
    let i0 = cubic_index(channel.interpolation, k0, 1);
    let q0 = quat_from_gltf(*values.get(i0)?);
    if k0 == k1 || channel.interpolation == InterpolationMode::Step {
        return Some(q0);
    }
    let i1 = cubic_index(channel.interpolation, k1, 1);
    let q1 = quat_from_gltf(*values.get(i1)?);
    if channel.interpolation == InterpolationMode::Linear {
        return Some(slerp_shortest(q0, q1, t));
    }
    let td = channel.inputs[k1] - channel.inputs[k0];
    let out0 = vec4_from_gltf(*values.get(k0 * 3 + 2)?);
    let in1 = vec4_from_gltf(*values.get(k1 * 3)?);
    let v0 = vec4_from_gltf(*values.get(i0)?);
    let v1 = vec4_from_gltf(*values.get(i1)?);
    let interpolated = cubic_hermite_vec4(v0, out0, v1, in1, t, td);
    Some(
        quat_from_gltf([
            interpolated.x,
            interpolated.y,
            interpolated.z,
            interpolated.w,
        ])
        .normalize(),
    )
}

fn sample_weights(channel: &Channel, values: &[f32], time: f32) -> Option<Vec<f32>> {
    let n = channel.weight_count;
    if n == 0 {
        return None;
    }
    let (k0, k1, t) = keyframe_pair(&channel.inputs, time);
    let stride = n;
    let read_key = |key: usize| -> Option<Vec<f32>> {
        let start = cubic_index(channel.interpolation, key, stride);
        values.get(start..start + n).map(|s| s.to_vec())
    };
    let v0 = read_key(k0)?;
    if k0 == k1 || channel.interpolation == InterpolationMode::Step {
        return Some(v0);
    }
    let v1 = read_key(k1)?;
    if channel.interpolation == InterpolationMode::Linear {
        return Some(
            v0.iter()
                .zip(v1.iter())
                .map(|(a, b)| a + (b - a) * t)
                .collect(),
        );
    }
    let td = channel.inputs[k1] - channel.inputs[k0];
    let out0_start = k0 * 3 * stride + 2 * stride;
    let in1_start = k1 * 3 * stride;
    let out0 = values.get(out0_start..out0_start + n)?;
    let in1 = values.get(in1_start..in1_start + n)?;
    Some(
        (0..n)
            .map(|j| cubic_hermite(v0[j], out0[j], v1[j], in1[j], t, td))
            .collect(),
    )
}

fn quat_from_gltf(q: [f32; 4]) -> Quaternion {
    Quaternion::new(q[3], q[0], q[1], q[2])
}

fn vec4_from_gltf(q: [f32; 4]) -> Vector4 {
    Vector4::new(q[0], q[1], q[2], q[3])
}

fn slerp_shortest(a: Quaternion, mut b: Quaternion, t: f32) -> Quaternion {
    let mut dot = a.dot(b);
    if dot < 0.0 {
        b = -b;
        dot = -dot;
    }
    let dot = dot.clamp(0.0, 1.0);
    if 1.0 - dot <= 1e-6 {
        return a.nlerp(b, t);
    }
    a.slerp(b, t)
}

fn cubic_hermite(v0: f32, out0: f32, v1: f32, in1: f32, t: f32, td: f32) -> f32 {
    let t2 = t * t;
    let t3 = t2 * t;
    (2.0 * t3 - 3.0 * t2 + 1.0) * v0
        + (t3 - 2.0 * t2 + t) * out0 * td
        + (-2.0 * t3 + 3.0 * t2) * v1
        + (t3 - t2) * in1 * td
}

fn cubic_hermite_vec3(v0: Vector3, out0: Vector3, v1: Vector3, in1: Vector3, t: f32, td: f32) -> Vector3 {
    Vector3::new(
        cubic_hermite(v0.x, out0.x, v1.x, in1.x, t, td),
        cubic_hermite(v0.y, out0.y, v1.y, in1.y, t, td),
        cubic_hermite(v0.z, out0.z, v1.z, in1.z, t, td),
    )
}

fn cubic_hermite_vec4(v0: Vector4, out0: Vector4, v1: Vector4, in1: Vector4, t: f32, td: f32) -> Vector4 {
    Vector4::new(
        cubic_hermite(v0.x, out0.x, v1.x, in1.x, t, td),
        cubic_hermite(v0.y, out0.y, v1.y, in1.y, t, td),
        cubic_hermite(v0.z, out0.z, v1.z, in1.z, t, td),
        cubic_hermite(v0.w, out0.w, v1.w, in1.w, t, td),
    )
}

pub fn reset_to_rest_pose(root: &mut Root) {
    for node in &mut root.nodes {
        node.translation = node.rest_translation;
        node.rotation = node.rest_rotation;
        node.scale = node.rest_scale;
        node.weights = node.rest_weights.clone();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(interpolation: InterpolationMode, inputs: Vec<f32>) -> Channel {
        Channel {
            node: 0,
            property: Property::Translation,
            interpolation,
            inputs,
            outputs: ChannelOutputs::Translations(vec![]),
            weight_count: 0,
        }
    }

    #[test]
    fn linear_translation_midpoint() {
        let ch = channel(InterpolationMode::Linear, vec![0.0, 1.0]);
        let values = [[0.0, 0.0, 0.0], [2.0, 4.0, 6.0]];
        let v = sample_vec3(&ch, &values, 0.5).unwrap();
        assert!((v.x - 1.0).abs() < 1e-5);
        assert!((v.y - 2.0).abs() < 1e-5);
        assert!((v.z - 3.0).abs() < 1e-5);
    }

    #[test]
    fn step_holds_previous_key() {
        let ch = channel(InterpolationMode::Step, vec![0.0, 1.0]);
        let values = [[0.0, 0.0, 0.0], [2.0, 0.0, 0.0]];
        let v = sample_vec3(&ch, &values, 0.75).unwrap();
        assert_eq!(v.x, 0.0);
    }

    #[test]
    fn clamps_before_first_and_after_last() {
        let ch = channel(InterpolationMode::Linear, vec![1.0, 2.0]);
        let values = [[1.0, 0.0, 0.0], [3.0, 0.0, 0.0]];
        assert_eq!(sample_vec3(&ch, &values, 0.0).unwrap().x, 1.0);
        assert_eq!(sample_vec3(&ch, &values, 5.0).unwrap().x, 3.0);
    }

    #[test]
    fn slerp_takes_shortest_path() {
        let a = Quaternion::new(1.0, 0.0, 0.0, 0.0);
        let b = Quaternion::new(-1.0, 0.0, 0.0, 0.0);
        let q = slerp_shortest(a, b, 0.5);
        assert!(q.s.abs() > 0.99);
    }
}
