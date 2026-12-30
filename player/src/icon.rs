pub fn render() -> image::RgbaImage {
    image::load_from_memory(include_bytes!("../../rize.png"))
        .unwrap()
        .thumbnail(96, 96)
        .to_rgba8()
}
