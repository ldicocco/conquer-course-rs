//! A binary glTF 2.0 file (`.glb`) written by hand: the skeleton as a node tree,
//! the body as one skinned mesh, the clips as animations.
//!
//! Only what the runner needs is written, and the JSON comes from structs, so the
//! keys always come out in the same order: the file is the same bytes every time.

use std::iter;

use glam::{Quat, Vec3};
use serde::Serialize;

use crate::body::{Paint, Surface, parts};
use crate::clips::Clip;
use crate::skeleton::{Bone, Skeleton};

// ANCHOR: json
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Root {
    asset: Asset,
    scene: usize,
    scenes: Vec<Scene>,
    nodes: Vec<Node>,
    meshes: Vec<Mesh>,
    materials: Vec<Material>,
    skins: Vec<Skin>,
    animations: Vec<Animation>,
    accessors: Vec<Accessor>,
    buffer_views: Vec<BufferView>,
    buffers: Vec<Buffer>,
}

#[derive(Serialize)]
struct Asset {
    version: &'static str,
    generator: &'static str,
}

#[derive(Serialize)]
struct Scene {
    nodes: Vec<usize>,
}

#[derive(Serialize, Default)]
struct Node {
    name: &'static str,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    children: Vec<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    translation: Option<[f32; 3]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    mesh: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    skin: Option<usize>,
}

#[derive(Serialize)]
struct Mesh {
    name: &'static str,
    primitives: Vec<Primitive>,
}

#[derive(Serialize)]
struct Primitive {
    attributes: Attributes,
    indices: usize,
    material: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "SCREAMING_SNAKE_CASE")]
struct Attributes {
    position: usize,
    normal: usize,
    joints_0: usize,
    weights_0: usize,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Material {
    name: &'static str,
    pbr_metallic_roughness: Pbr,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Pbr {
    base_color_factor: [f32; 4],
    metallic_factor: f32,
    roughness_factor: f32,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Skin {
    name: &'static str,
    inverse_bind_matrices: usize,
    skeleton: usize,
    joints: Vec<usize>,
}

#[derive(Serialize)]
struct Animation {
    name: &'static str,
    channels: Vec<Channel>,
    samplers: Vec<Sampler>,
}

#[derive(Serialize)]
struct Channel {
    sampler: usize,
    target: Target,
}

#[derive(Serialize)]
struct Target {
    node: usize,
    path: &'static str,
}

#[derive(Serialize)]
struct Sampler {
    input: usize,
    output: usize,
    interpolation: &'static str,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Accessor {
    buffer_view: usize,
    component_type: u32,
    count: usize,
    #[serde(rename = "type")]
    kind: Kind,
    #[serde(skip_serializing_if = "Option::is_none")]
    min: Option<Vec<f32>>,
    #[serde(skip_serializing_if = "Option::is_none")]
    max: Option<Vec<f32>>,
}

/// What one element of an accessor is: written as `SCALAR`, `VEC3`, ...
#[derive(Clone, Copy, Serialize)]
#[serde(rename_all = "UPPERCASE")]
enum Kind {
    Scalar,
    Vec3,
    Vec4,
    Mat4,
}

impl Kind {
    /// Numbers per element.
    const fn width(self) -> usize {
        match self {
            Kind::Scalar => 1,
            Kind::Vec3 => 3,
            Kind::Vec4 => 4,
            Kind::Mat4 => 16,
        }
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct BufferView {
    buffer: usize,
    byte_offset: usize,
    byte_length: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    target: Option<u32>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
struct Buffer {
    byte_length: usize,
}
// ANCHOR_END: json

// ANCHOR: bin
const FLOAT: u32 = 5126;
const UNSIGNED_SHORT: u32 = 5123;
const ARRAY_BUFFER: u32 = 34962;
const ELEMENT_ARRAY_BUFFER: u32 = 34963;

/// The binary chunk, and the views and accessors that describe what is in it.
#[derive(Default)]
struct Bin {
    bytes: Vec<u8>,
    views: Vec<BufferView>,
    accessors: Vec<Accessor>,
}

impl Bin {
    /// Append one accessor's data (little-endian) in a view of its own, aligned to
    /// 4 bytes. Returns the accessor's index.
    fn push(
        &mut self,
        kind: Kind,
        component_type: u32,
        count: usize,
        data: &[u8],
        target: Option<u32>,
    ) -> usize {
        self.bytes.resize(self.bytes.len().next_multiple_of(4), 0);
        self.views.push(BufferView {
            buffer: 0,
            byte_offset: self.bytes.len(),
            byte_length: data.len(),
            target,
        });
        self.bytes.extend_from_slice(data);
        self.accessors.push(Accessor {
            buffer_view: self.views.len() - 1,
            component_type,
            count,
            kind,
            min: None,
            max: None,
        });
        self.accessors.len() - 1
    }

    fn floats(&mut self, kind: Kind, data: &[f32]) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|f| f.to_le_bytes()).collect();
        self.push(kind, FLOAT, data.len() / kind.width(), &bytes, None)
    }

    /// Vertex positions, with the bounds glTF requires.
    fn positions(&mut self, data: &[Vec3]) -> usize {
        let flat: Vec<f32> = data.iter().flat_map(Vec3::to_array).collect();
        let i = self.floats(Kind::Vec3, &flat);
        let (lo, hi) = data.iter().fold(
            (Vec3::splat(f32::INFINITY), Vec3::splat(f32::NEG_INFINITY)),
            |(lo, hi), &v| (lo.min(v), hi.max(v)),
        );
        self.accessors[i].min = Some(lo.to_array().to_vec());
        self.accessors[i].max = Some(hi.to_array().to_vec());
        self.views[self.accessors[i].buffer_view].target = Some(ARRAY_BUFFER);
        i
    }

    fn vertex_floats(&mut self, kind: Kind, data: &[f32]) -> usize {
        let i = self.floats(kind, data);
        self.views[self.accessors[i].buffer_view].target = Some(ARRAY_BUFFER);
        i
    }

    fn shorts(&mut self, kind: Kind, data: &[u16], target: u32) -> usize {
        let bytes: Vec<u8> = data.iter().flat_map(|s| s.to_le_bytes()).collect();
        let count = data.len() / kind.width();
        self.push(kind, UNSIGNED_SHORT, count, &bytes, Some(target))
    }

    /// Key times, with the bounds glTF requires of an animation's input.
    fn times(&mut self, data: &[f32]) -> usize {
        let i = self.floats(Kind::Scalar, data);
        self.accessors[i].min = Some(vec![data[0]]);
        self.accessors[i].max = Some(vec![data[data.len() - 1]]);
        i
    }
}
// ANCHOR_END: bin

/// sRGB to linear, as glTF stores colors.
fn linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        libm::powf((c + 0.055) / 1.055, 2.4)
    }
}

/// Node 0 is the character's root, node 1 the mesh, then one node per joint.
const FIRST_JOINT: usize = 2;

fn node_of(bone: Bone) -> usize {
    FIRST_JOINT + bone.index()
}

// ANCHOR: write
/// The whole file.
pub fn write(skeleton: &Skeleton) -> Vec<u8> {
    let mut bin = Bin::default();

    // The skeleton: one node per joint, at its offset from its parent.
    let mut nodes = vec![
        Node {
            name: "Runner",
            children: vec![1, node_of(Bone::Hips)],
            ..Node::default()
        },
        Node {
            name: "Body",
            mesh: Some(0),
            skin: Some(0),
            ..Node::default()
        },
    ];
    nodes.extend(Bone::ALL.map(|bone| {
        Node {
            name: bone.name(),
            children: Bone::ALL
                .into_iter()
                .filter(|b| b.parent() == Some(bone))
                .map(node_of)
                .collect(),
            translation: Some(skeleton.offset(bone).to_array()),
            ..Node::default()
        }
    }));

    // ANCHOR: primitives
    // The body: one primitive per paint, every vertex bound to one joint.
    let parts = parts(skeleton);
    let primitives = Paint::ALL
        .iter()
        .enumerate()
        .map(|(material, &paint)| {
            let mut all = Surface::default();
            let mut joints: Vec<u16> = Vec::new();
            for part in parts.iter().filter(|p| p.paint == paint) {
                let s = Surface::of(part.shape);
                let first = all.next_index();
                let joint = u16::try_from(part.bone.index()).expect("16 joints");
                let vertices = s.positions.len();
                joints.extend(iter::repeat_n([joint, 0, 0, 0], vertices).flatten());
                all.indices.extend(s.indices.iter().map(|i| first + i));
                all.positions.extend(s.positions);
                all.normals.extend(s.normals);
            }
            let weights = [1.0, 0.0, 0.0, 0.0].repeat(all.positions.len());
            let normals: Vec<f32> =
                all.normals.iter().flat_map(Vec3::to_array).collect();
            let indices: Vec<u16> = all
                .indices
                .iter()
                .map(|&i| u16::try_from(i).expect("at most 65,536 vertices"))
                .collect();
            Primitive {
                attributes: Attributes {
                    position: bin.positions(&all.positions),
                    normal: bin.vertex_floats(Kind::Vec3, &normals),
                    joints_0: bin.shorts(Kind::Vec4, &joints, ARRAY_BUFFER),
                    weights_0: bin.vertex_floats(Kind::Vec4, &weights),
                },
                indices: bin.shorts(Kind::Scalar, &indices, ELEMENT_ARRAY_BUFFER),
                material,
            }
        })
        .collect();
    // ANCHOR_END: primitives

    let materials: Vec<Material> = Paint::ALL
        .map(|paint| {
            let [r, g, b] = paint.srgb().map(linear);
            Material {
                name: paint.name(),
                pbr_metallic_roughness: Pbr {
                    base_color_factor: [r, g, b, 1.0],
                    metallic_factor: 0.0,
                    roughness_factor: 0.85,
                },
            }
        })
        .into();

    // ANCHOR: skin
    // The skin: joints at rest have no rotation, so each inverse bind matrix only
    // moves its joint back to the origin (column-major 4×4).
    let inverse_binds: Vec<f32> = Bone::ALL
        .iter()
        .flat_map(|&bone| {
            let p = skeleton.joint(bone);
            [
                1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, -p.x, -p.y,
                -p.z, 1.0,
            ]
        })
        .collect();
    let skin = Skin {
        name: "Runner",
        inverse_bind_matrices: bin.floats(Kind::Mat4, &inverse_binds),
        skeleton: node_of(Bone::Hips),
        joints: Bone::ALL.map(node_of).to_vec(),
    };
    // ANCHOR_END: skin

    // ANCHOR: animations
    // The clips: a rotation curve for every animated joint and a translation curve
    // for the hips, all on the same key times.
    let animations: Vec<Animation> = Clip::ALL
        .map(|clip| {
            let keys = clip.keys();
            let input = bin.times(&keys.iter().map(|k| k.at).collect::<Vec<_>>());
            let mut channels = Vec::new();
            let mut samplers = Vec::new();
            for bone in Bone::ALL.into_iter().filter(|b| b.is_animated()) {
                let turns: Vec<f32> =
                    keys.iter().flat_map(|k| quat(k.rotation(bone))).collect();
                samplers.push(Sampler {
                    input,
                    output: bin.floats(Kind::Vec4, &turns),
                    interpolation: "LINEAR",
                });
                channels.push(Channel {
                    sampler: samplers.len() - 1,
                    target: Target {
                        node: node_of(bone),
                        path: "rotation",
                    },
                });
            }
            let rest = skeleton.joint(Bone::Hips);
            let hips: Vec<f32> = keys
                .iter()
                .flat_map(|k| [rest.x + k.hips.0, rest.y + k.hips.1, rest.z])
                .collect();
            samplers.push(Sampler {
                input,
                output: bin.floats(Kind::Vec3, &hips),
                interpolation: "LINEAR",
            });
            channels.push(Channel {
                sampler: samplers.len() - 1,
                target: Target {
                    node: node_of(Bone::Hips),
                    path: "translation",
                },
            });
            Animation {
                name: clip.name(),
                channels,
                samplers,
            }
        })
        .into();
    // ANCHOR_END: animations

    bin.bytes.resize(bin.bytes.len().next_multiple_of(4), 0);
    let root = Root {
        asset: Asset {
            version: "2.0",
            generator: "cc-rig",
        },
        scene: 0,
        scenes: vec![Scene { nodes: vec![0] }],
        nodes,
        meshes: vec![Mesh {
            name: "Body",
            primitives,
        }],
        materials,
        skins: vec![skin],
        animations,
        accessors: bin.accessors,
        buffer_views: bin.views,
        buffers: vec![Buffer {
            byte_length: bin.bytes.len(),
        }],
    };
    let json = serde_json::to_vec(&root).expect("the glTF JSON serializes");
    container(json, bin.bytes)
}
// ANCHOR_END: write

/// A quaternion as glTF stores it: x, y, z, w.
fn quat(q: Quat) -> [f32; 4] {
    q.to_array()
}

// ANCHOR: container
/// The GLB container: a 12-byte header, then the JSON chunk (padded with spaces)
/// and the binary chunk (padded with zeros), each with its length and type.
fn container(mut json: Vec<u8>, mut bin: Vec<u8>) -> Vec<u8> {
    json.resize(json.len().next_multiple_of(4), b' ');
    bin.resize(bin.len().next_multiple_of(4), 0);
    let total = 12 + 8 + json.len() + 8 + bin.len();
    let word = |n: usize| u32::try_from(n).expect("a glb under 4 GiB").to_le_bytes();
    let mut out = Vec::with_capacity(total);
    out.extend_from_slice(b"glTF");
    out.extend_from_slice(&2u32.to_le_bytes());
    out.extend_from_slice(&word(total));
    out.extend_from_slice(&word(json.len()));
    out.extend_from_slice(b"JSON");
    out.extend_from_slice(&json);
    out.extend_from_slice(&word(bin.len()));
    out.extend_from_slice(b"BIN\0");
    out.extend_from_slice(&bin);
    out
}
// ANCHOR_END: container
