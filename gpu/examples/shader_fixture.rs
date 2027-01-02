use lutinrs_gpu::triangle_shader_words;
use std::io;

fn main() -> io::Result<()> {
    let directory = std::path::Path::new("target/lutinrs-gpu-shaders");
    std::fs::create_dir_all(directory)?;
    let (vertex, fragment) = triangle_shader_words();
    for (name, module) in [("triangle.vert.spv", vertex), ("triangle.frag.spv", fragment)] {
        let bytes: Vec<u8> = module.into_iter().flat_map(u32::to_le_bytes).collect();
        std::fs::write(directory.join(name), bytes)?;
    }
    use lutinrs_gpu::shader::{Float, Float2, Float3, Float4, Graph, validate_link};
    let mut graph = Graph::new().map_err(io::Error::other)?;
    let normal = graph.input::<Float3>(0).map_err(io::Error::other)?;
    let normal = graph.normalize(normal).map_err(io::Error::other)?;
    let light = graph.constant::<Float3>(&[0.0, 0.0, 1.0]).map_err(io::Error::other)?;
    let intensity = graph.dot(normal, light).map_err(io::Error::other)?;
    let zero = graph.constant::<Float>(&[0.0]).map_err(io::Error::other)?;
    let one = graph.constant::<Float>(&[1.0]).map_err(io::Error::other)?;
    let intensity = graph.clamp(intensity, zero, one).map_err(io::Error::other)?;
    let rgb = graph.scale(light, intensity).map_err(io::Error::other)?;
    let color = graph.rgba(rgb, one).map_err(io::Error::other)?;
    let compiled = graph.fragment(color).map_err(io::Error::other)?;
    let mut vertex = Graph::new().map_err(io::Error::other)?;
    let position = vertex.input::<Float4>(0).map_err(io::Error::other)?;
    let normal = vertex.input::<Float3>(1).map_err(io::Error::other)?;
    let varying = vertex.varying(0, normal).map_err(io::Error::other)?;
    let vertex = vertex.vertex(position, &[varying]).map_err(io::Error::other)?;
    validate_link(&vertex, &compiled).map_err(io::Error::other)?;
    let vertex_bytes: Vec<u8> = vertex.spirv.into_iter().flat_map(u32::to_le_bytes).collect();
    std::fs::write(directory.join("graph.vert.spv"), vertex_bytes)?;
    std::fs::write(directory.join("graph.vert.metal"), vertex.metal)?;
    let bytes: Vec<u8> = compiled.spirv.into_iter().flat_map(u32::to_le_bytes).collect();
    std::fs::write(directory.join("graph.frag.spv"), bytes)?;
    std::fs::write(directory.join("graph.frag.metal"), compiled.metal)?;
    let mut texture_graph = Graph::new().map_err(io::Error::other)?;
    let texture = texture_graph.texture2d(0).map_err(io::Error::other)?;
    let sampler = texture_graph.sampler(1).map_err(io::Error::other)?;
    let uv = texture_graph.input::<Float2>(0).map_err(io::Error::other)?;
    let sampled = texture_graph.sample(texture, sampler, uv).map_err(io::Error::other)?;
    let sampled = texture_graph.fragment(sampled).map_err(io::Error::other)?;
    let bytes: Vec<u8> = sampled.spirv.into_iter().flat_map(u32::to_le_bytes).collect();
    std::fs::write(directory.join("texture.frag.spv"), bytes)?;
    std::fs::write(directory.join("texture.frag.metal"), sampled.metal)?;
    Ok(())
}
