use crate::geometry::{PixelRect, Rect, ViewTransform};
use crate::shape::{Color, Shape, ShapeKind, HIGHLIGHTER_ALPHA, TEXT_FONT_SIZE};
use crate::util::ensure_parent_dir;
use cairo::{Context, FontSlant, FontWeight, Format, ImageSurface, LineCap, LineJoin};
use snapread_core::{Result, SnapreadError};
use std::f64::consts::TAU;
use std::fs::File;
use std::path::Path;

fn cairo_error(context: &str, err: impl std::fmt::Display) -> SnapreadError {
    SnapreadError::Backend(format!("{context}: {err}"))
}

pub fn load_png(path: &Path) -> Result<ImageSurface> {
    let mut file = File::open(path)
        .map_err(|err| SnapreadError::io(format!("打开图片失败: {}", path.display()), err))?;
    ImageSurface::create_from_png(&mut file)
        .map_err(|err| cairo_error(&format!("解码 PNG 失败: {}", path.display()), err))
}

/// 后台线程解码后把 surface 数据所有权移交给 GTK 主线程, 避免像素拷贝。
pub fn load_png_transfer(path: &Path) -> Result<cairo::ImageSurfaceDataOwned> {
    let surface = load_png(path)?;
    surface
        .take_data()
        .map_err(|err| cairo_error("准备图片数据失败", err))
}

pub fn save_png(surface: &ImageSurface, path: &Path) -> Result<()> {
    ensure_parent_dir(path)?;
    let mut file = File::create(path)
        .map_err(|err| SnapreadError::io(format!("创建 PNG 失败: {}", path.display()), err))?;
    surface
        .write_to_png(&mut file)
        .map_err(|err| cairo_error(&format!("写入 PNG 失败: {}", path.display()), err))
}

pub fn composite_region(
    input: &ImageSurface,
    region: PixelRect,
    shapes: &[Shape],
) -> Result<ImageSurface> {
    if region.width <= 0 || region.height <= 0 {
        return Err(SnapreadError::Backend("选区为空".into()));
    }
    let output = ImageSurface::create(Format::ARgb32, region.width, region.height)
        .map_err(|err| cairo_error("创建导出 surface 失败", err))?;
    let ctx = Context::new(&output).map_err(|err| cairo_error("创建 Cairo 上下文失败", err))?;

    ctx.save()
        .map_err(|err| cairo_error("保存 Cairo 状态失败", err))?;
    ctx.rectangle(0.0, 0.0, region.width as f64, region.height as f64);
    ctx.clip();
    ctx.set_source_surface(input, -(region.x as f64), -(region.y as f64))
        .map_err(|err| cairo_error("设置源图片失败", err))?;
    ctx.paint()
        .map_err(|err| cairo_error("绘制选区底图失败", err))?;
    ctx.restore()
        .map_err(|err| cairo_error("恢复 Cairo 状态失败", err))?;

    ctx.save()
        .map_err(|err| cairo_error("保存 Cairo 状态失败", err))?;
    ctx.translate(-(region.x as f64), -(region.y as f64));
    ctx.rectangle(
        region.x as f64,
        region.y as f64,
        region.width as f64,
        region.height as f64,
    );
    ctx.clip();
    for shape in shapes {
        draw_shape(&ctx, shape)?;
    }
    ctx.restore()
        .map_err(|err| cairo_error("恢复 Cairo 状态失败", err))?;
    output.flush();
    Ok(output)
}

pub fn export_png(
    input_png: &Path,
    output_png: &Path,
    selection: Rect,
    shapes: &[Shape],
) -> Result<()> {
    let input = load_png(input_png)?;
    let bounds = Rect::new(0.0, 0.0, input.width() as f64, input.height() as f64);
    let region = selection
        .to_pixel_rect(bounds)
        .ok_or_else(|| SnapreadError::Backend("选区为空或超出图片范围".into()))?;
    let output = composite_region(&input, region, shapes)?;
    save_png(&output, output_png)
}

pub fn paint_background(
    ctx: &Context,
    image: &ImageSurface,
    view: &ViewTransform,
    view_size: (f64, f64),
    selection: Option<Rect>,
) -> Result<()> {
    ctx.save()
        .map_err(|err| cairo_error("保存 Cairo 状态失败", err))?;
    ctx.set_source_rgb(0.0, 0.0, 0.0);
    ctx.rectangle(0.0, 0.0, view_size.0, view_size.1);
    ctx.fill().map_err(|err| cairo_error("绘制背景失败", err))?;

    paint_image_fit(ctx, image, view)?;

    let image_view =
        view.image_rect_to_view(Rect::new(0.0, 0.0, view.image_size.0, view.image_size.1));
    ctx.set_source_rgba(0.0, 0.0, 0.0, 0.55);
    ctx.rectangle(
        image_view.x,
        image_view.y,
        image_view.width,
        image_view.height,
    );
    ctx.fill()
        .map_err(|err| cairo_error("绘制压暗层失败", err))?;

    if let Some(selection) = selection {
        let selection_view = view.image_rect_to_view(selection);
        ctx.save()
            .map_err(|err| cairo_error("保存 Cairo 状态失败", err))?;
        ctx.rectangle(
            selection_view.x,
            selection_view.y,
            selection_view.width,
            selection_view.height,
        );
        ctx.clip();
        paint_image_fit(ctx, image, view)?;
        ctx.restore()
            .map_err(|err| cairo_error("恢复 Cairo 状态失败", err))?;
    }
    ctx.restore()
        .map_err(|err| cairo_error("恢复 Cairo 状态失败", err))
}

fn paint_image_fit(ctx: &Context, image: &ImageSurface, view: &ViewTransform) -> Result<()> {
    ctx.save()
        .map_err(|err| cairo_error("保存 Cairo 状态失败", err))?;
    ctx.translate(view.offset.x, view.offset.y);
    ctx.scale(view.scale, view.scale);
    ctx.set_source_surface(image, 0.0, 0.0)
        .map_err(|err| cairo_error("设置背景图片失败", err))?;
    ctx.rectangle(0.0, 0.0, view.image_size.0, view.image_size.1);
    ctx.fill()
        .map_err(|err| cairo_error("绘制背景图片失败", err))?;
    ctx.restore()
        .map_err(|err| cairo_error("恢复 Cairo 状态失败", err))
}

pub fn paint_shapes_view(
    ctx: &Context,
    view: &ViewTransform,
    selection: Option<Rect>,
    shapes: &[Shape],
) -> Result<()> {
    if shapes.is_empty() {
        return Ok(());
    }
    ctx.save()
        .map_err(|err| cairo_error("保存 Cairo 状态失败", err))?;
    ctx.translate(view.offset.x, view.offset.y);
    ctx.scale(view.scale, view.scale);
    if let Some(selection) = selection {
        ctx.rectangle(selection.x, selection.y, selection.width, selection.height);
        ctx.clip();
    }
    for shape in shapes {
        draw_shape(ctx, shape)?;
    }
    ctx.restore()
        .map_err(|err| cairo_error("恢复 Cairo 状态失败", err))
}

pub fn draw_shape(ctx: &Context, shape: &Shape) -> Result<()> {
    ctx.save()
        .map_err(|err| cairo_error("保存 Cairo 状态失败", err))?;
    ctx.set_line_join(LineJoin::Round);
    ctx.set_line_cap(LineCap::Round);
    let Color { r, g, b } = shape.color;
    match &shape.kind {
        ShapeKind::Pen { points } => {
            ctx.set_source_rgba(r, g, b, 1.0);
            ctx.set_line_width(shape.line_width);
            draw_polyline(ctx, points, shape.line_width)?;
        }
        ShapeKind::Highlighter { points } => {
            ctx.set_source_rgba(r, g, b, HIGHLIGHTER_ALPHA);
            ctx.set_line_width(shape.line_width * 2.0);
            ctx.set_line_cap(LineCap::Square);
            draw_polyline(ctx, points, shape.line_width * 2.0)?;
        }
        ShapeKind::Arrow { start, end } => {
            ctx.set_source_rgba(r, g, b, 1.0);
            ctx.set_line_width(shape.line_width);
            ctx.move_to(start.x, start.y);
            ctx.line_to(end.x, end.y);
            ctx.stroke()
                .map_err(|err| cairo_error("绘制箭头失败", err))?;
            let angle = (end.y - start.y).atan2(end.x - start.x);
            let head = (shape.line_width * 3.0).max(12.0);
            let spread = 0.5;
            for delta in [-spread, spread] {
                let hx = end.x - head * (angle + delta).cos();
                let hy = end.y - head * (angle + delta).sin();
                ctx.move_to(end.x, end.y);
                ctx.line_to(hx, hy);
            }
            ctx.stroke()
                .map_err(|err| cairo_error("绘制箭头头部失败", err))?;
        }
        ShapeKind::Rect { rect } => {
            ctx.set_source_rgba(r, g, b, 1.0);
            ctx.set_line_width(shape.line_width);
            ctx.rectangle(rect.x, rect.y, rect.width, rect.height);
            ctx.stroke()
                .map_err(|err| cairo_error("绘制矩形失败", err))?;
        }
        ShapeKind::Text { position, text } => {
            let font_size = TEXT_FONT_SIZE.max(shape.line_width * 2.0);
            ctx.select_font_face("Sans", FontSlant::Normal, FontWeight::Normal);
            ctx.set_font_size(font_size);
            ctx.set_source_rgba(r, g, b, 1.0);
            ctx.move_to(position.x, position.y + font_size);
            ctx.show_text(text)
                .map_err(|err| cairo_error("绘制文字失败", err))?;
        }
    }
    ctx.restore()
        .map_err(|err| cairo_error("恢复 Cairo 状态失败", err))
}

fn draw_polyline(ctx: &Context, points: &[crate::geometry::Point], width: f64) -> Result<()> {
    let Some(first) = points.first() else {
        return Ok(());
    };
    if points.len() == 1 {
        ctx.arc(first.x, first.y, (width / 2.0).max(1.0), 0.0, TAU);
        ctx.fill().map_err(|err| cairo_error("绘制点失败", err))?;
        return Ok(());
    }
    ctx.move_to(first.x, first.y);
    for point in &points[1..] {
        ctx.line_to(point.x, point.y);
    }
    ctx.stroke().map_err(|err| cairo_error("绘制折线失败", err))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Point, Rect};
    use crate::shape::{Color, LINE_WIDTHS};
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn test_dir(tag: &str) -> PathBuf {
        static COUNTER: AtomicUsize = AtomicUsize::new(0);
        let n = COUNTER.fetch_add(1, Ordering::SeqCst);
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/test-tmp")
            .join(format!("annotate-render-{tag}-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn make_input(width: i32, height: i32) -> ImageSurface {
        let surface = ImageSurface::create(Format::ARgb32, width, height).unwrap();
        let ctx = Context::new(&surface).unwrap();
        ctx.set_source_rgb(1.0, 0.0, 0.0);
        ctx.paint().unwrap();
        ctx.set_source_rgb(0.0, 1.0, 0.0);
        ctx.rectangle((width / 2) as f64, 0.0, (width / 2) as f64, height as f64);
        ctx.fill().unwrap();
        surface.flush();
        surface
    }

    fn pixel(surface: &ImageSurface, x: i32, y: i32) -> (u8, u8, u8, u8) {
        let mut result = (0, 0, 0, 0);
        surface
            .with_data(|data| {
                let stride = surface.stride() as usize;
                let offset = y as usize * stride + x as usize * 4;
                result = (
                    data[offset + 2],
                    data[offset + 1],
                    data[offset],
                    data[offset + 3],
                );
            })
            .unwrap();
        result
    }

    #[test]
    fn export_crops_original_resolution_and_composites_shapes() {
        let dir = test_dir("export");
        let input_path = dir.join("input.png");
        let output_path = dir.join("out").join("result.png");
        let input = make_input(100, 80);
        save_png(&input, &input_path).unwrap();

        let selection = Rect::new(40.0, 10.0, 30.0, 20.0);
        let pen = Shape::pen(
            vec![Point::new(45.0, 20.0), Point::new(65.0, 20.0)],
            Color::BLUE,
            LINE_WIDTHS[2],
        );
        export_png(&input_path, &output_path, selection, &[pen]).unwrap();

        let exported = load_png(&output_path).unwrap();
        assert_eq!(exported.width(), 30);
        assert_eq!(exported.height(), 20);
        // 选区左上角来自原图左半边的红色, 右半边来自绿色。
        let left = pixel(&exported, 0, 0);
        assert_eq!((left.0, left.1, left.2), (255, 0, 0));
        let right = pixel(&exported, 25, 0);
        assert_eq!((right.0, right.1, right.2), (0, 255, 0));
        // 蓝色画笔落在选区内部相对坐标 (5..25, 10) 附近。
        let painted = pixel(&exported, 10, 10);
        assert!(painted.2 > 200 && painted.0 < 80, "painted={painted:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn highlighter_is_semi_transparent() {
        let input = ImageSurface::create(Format::ARgb32, 40, 20).unwrap();
        let ctx = Context::new(&input).unwrap();
        ctx.set_source_rgb(1.0, 1.0, 1.0);
        ctx.paint().unwrap();
        input.flush();
        let shape = Shape::highlighter(
            vec![Point::new(5.0, 10.0), Point::new(35.0, 10.0)],
            Color::RED,
            LINE_WIDTHS[2],
        );
        let output = composite_region(
            &input,
            PixelRect {
                x: 0,
                y: 0,
                width: 40,
                height: 20,
            },
            &[shape],
        )
        .unwrap();
        let center = pixel(&output, 20, 10);
        assert_eq!(center.0, 255);
        assert!(center.1 > 100 && center.1 < 230, "center={center:?}");
        assert!(center.2 > 100 && center.2 < 230, "center={center:?}");
    }

    #[test]
    fn all_shape_kinds_render_without_error() {
        let input = make_input(120, 100);
        let shapes = vec![
            Shape::pen(vec![Point::new(5.0, 5.0)], Color::WHITE, LINE_WIDTHS[0]),
            Shape::highlighter(
                vec![Point::new(10.0, 20.0), Point::new(40.0, 20.0)],
                Color::YELLOW,
                LINE_WIDTHS[1],
            ),
            Shape::arrow(
                Point::new(10.0, 40.0),
                Point::new(60.0, 40.0),
                Color::GREEN,
                LINE_WIDTHS[1],
            ),
            Shape::rect(
                Rect::new(10.0, 55.0, 40.0, 20.0),
                Color::RED,
                LINE_WIDTHS[1],
            ),
            Shape::text(
                Point::new(10.0, 80.0),
                "hello",
                Color::WHITE,
                LINE_WIDTHS[1],
            ),
        ];
        let output = composite_region(
            &input,
            PixelRect {
                x: 0,
                y: 0,
                width: 120,
                height: 100,
            },
            &shapes,
        )
        .unwrap();
        assert_eq!(output.width(), 120);
        assert_eq!(output.height(), 100);
    }

    #[test]
    fn load_png_transfer_moves_surface_without_changing_pixels() {
        let dir = test_dir("transfer");
        let input_path = dir.join("input.png");
        let input = make_input(40, 30);
        save_png(&input, &input_path).unwrap();
        let owned = load_png_transfer(&input_path).unwrap();
        let surface = owned.into_inner();
        assert_eq!(surface.width(), 40);
        assert_eq!(surface.height(), 30);
        let left = pixel(&surface, 0, 0);
        assert_eq!((left.0, left.1, left.2), (255, 0, 0));
        let right = pixel(&surface, 35, 0);
        assert_eq!((right.0, right.1, right.2), (0, 255, 0));
        let _ = std::fs::remove_dir_all(dir);
    }
}
