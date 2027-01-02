//! Fixed SPIR-V 1.0 shaders for the first native triangle acceptance.
//! Instructions use Khronos SPIR-V grammar. No external compiler at runtime.
fn header(bound: u32) -> Vec<u32> {
    vec![0x0723_0203, 0x0001_0000, 0, bound, 0]
}

fn instruction(words: &mut Vec<u32>, op: u16, operands: &[u32]) {
    words.push(((operands.len() as u32 + 1) << 16) | u32::from(op));
    words.extend_from_slice(operands);
}

/// Fixed vertex and fragment modules for a green triangle. The vertex module
/// accepts a vec2 at location 0 and emits clip-space Position; the fragment
/// module writes opaque green at location 0. This is not yet a shader language.
pub fn triangle_shader_words() -> (Vec<u32>, Vec<u32>) {
    let mut v = header(23);
    let mut op = |opcode, operands: &[u32]| instruction(&mut v, opcode, operands);
    op(17, &[1]); // Shader capability
    op(14, &[0, 1]); // Logical / GLSL450
    op(15, &[0, 16, 0x6e69_616d, 0, 14, 15]); // Vertex main
    op(71, &[14, 30, 0]); // input Location 0
    op(72, &[10, 0, 11, 0]); // Position member
    op(71, &[10, 2]); // Block
    op(19, &[1]); // void
    op(33, &[2, 1]); // function type
    op(22, &[3, 32]); // float
    op(23, &[4, 3, 2]); // vec2
    op(23, &[5, 3, 4]); // vec4
    op(21, &[6, 32, 0]); // uint
    op(43, &[6, 7, 0]); // member index
    op(43, &[3, 8, 0]); // 0.0
    op(43, &[3, 9, 1.0f32.to_bits()]); // 1.0
    op(30, &[10, 5]); // per-vertex block
    op(32, &[11, 1, 4]); // input pointer
    op(32, &[12, 3, 10]); // output block pointer
    op(32, &[13, 3, 5]); // output vec4 pointer
    op(59, &[11, 14, 1]); // input variable
    op(59, &[12, 15, 3]); // output variable
    op(54, &[1, 16, 0, 2]); // main
    op(248, &[17]); // label
    op(61, &[4, 18, 14]); // load input
    op(81, &[3, 19, 18, 0]); // x
    op(81, &[3, 20, 18, 1]); // y
    op(80, &[5, 21, 19, 20, 8, 9]); // clip position
    op(65, &[13, 22, 15, 7]); // member pointer
    op(62, &[22, 21]);
    op(253, &[]);
    op(56, &[]);

    let mut f = header(12);
    let mut op = |opcode, operands: &[u32]| instruction(&mut f, opcode, operands);
    op(17, &[1]);
    op(14, &[0, 1]);
    op(15, &[4, 10, 0x6e69_616d, 0, 6]); // Fragment main
    op(16, &[10, 7]); // OriginUpperLeft
    op(71, &[6, 30, 0]); // output Location 0
    op(19, &[1]);
    op(33, &[2, 1]);
    op(22, &[3, 32]);
    op(23, &[4, 3, 4]);
    op(32, &[5, 3, 4]); // output pointer
    op(59, &[5, 6, 3]);
    op(43, &[3, 7, 0]);
    op(43, &[3, 8, 1.0f32.to_bits()]);
    op(44, &[4, 9, 7, 8, 7, 8]); // green
    op(54, &[1, 10, 0, 2]);
    op(248, &[11]);
    op(62, &[6, 9]);
    op(253, &[]);
    op(56, &[]);
    (v, f)
}

/// Fixed Metal equivalents of the triangle SPIR-V modules. Metal's viewport
/// y mapping is opposite Vulkan's, so this flips the input geometry y.
pub const TRIANGLE_METAL_SOURCE: &str = r#"
#include <metal_stdlib>
using namespace metal;
struct GpuVertexOut { float4 position [[position]]; };
vertex GpuVertexOut gpu_vertex(uint index [[vertex_id]]) {
    const float2 points[3] = {
        float2(-0.75, 0.75), float2(0.75, 0.75), float2(0.0, -0.75)
    };
    return GpuVertexOut{float4(points[index], 0.0, 1.0)};
}
fragment float4 gpu_fragment() { return float4(0.0, 1.0, 0.0, 1.0); }
"#;

pub(crate) fn matches_triangle_pixels(bytes: &[u8]) -> bool {
    let (pixels, rest) = bytes.as_chunks::<4>();
    if !rest.is_empty() || pixels.len() != 64 { return false; }
    pixels.iter().enumerate().all(|(index, pixel)| {
        let x = (index as i32 % 8) * 2 + 1;
        let y = (index as i32 / 8) * 2 + 1;
        let inside = (2..14).contains(&y) && 2 * x > y + 2 && 2 * x < 30 - y;
        *pixel == if inside { [0, 255, 0, 255] } else { [0, 0, 0, 255] }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn instruction_boundaries() {
        let (v, f) = triangle_shader_words();
        for module in [v, f] {
            assert_eq!(module[0], 0x0723_0203);
            assert_eq!(module[1], 0x0001_0000);
            let mut offset = 5;
            while offset < module.len() {
                let count = (module[offset] >> 16) as usize;
                assert_ne!(count, 0);
                offset += count;
            }
            assert_eq!(offset, module.len());
        }
    }
}

