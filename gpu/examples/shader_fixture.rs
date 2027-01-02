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
    Ok(())
}
