using System.Windows;
using System.Windows.Media;
using System.Windows.Media.Imaging;
using Drawing = System.Drawing;
using Drawing2D = System.Drawing.Drawing2D;

namespace MangoUI.Shell;

/// <summary>
/// The Mango UI mark: a mango with a dip in its left side, a stem and a leaf.
/// Drawn on a 120-unit grid and fitted to a 16×16 box; one definition is used for WPF (menu bar) and GDI+ (tray / shortcut icon).
/// Keep in step with mango_logo() in linux/mango-ui.
/// </summary>
public static class MangoLogo
{
    private const string BodyData =
        "M47,31 C66,31 84,45 85,66 C86,90 66,111 37,113 C22,114 11,109 11,98 " +
        "C11,89 23,81 22,71 C21,63 15,61 16,53 C18,39 32,31 47,31 Z";
    private const string LeafData = "M53,27 C56,10 72,1 96,13 C89,30 71,33 53,27 Z";
    private const string MidribData = "M55,26.5 C65,18 75,14 86,14";
    private const string StemData = "M47.5,33 C48,24 46.5,17 44,12";

    // The middle of the mark on its own grid, and the scale that makes it 16 units tall.
    private const double CentreX = 53.5, CentreY = 61.5, Fit = 16.0 / 107;

    private static Geometry Stroked(string data, double width) => Geometry.Parse(data).GetWidenedPathGeometry(
        new Pen(Brushes.Black, width) { StartLineCap = PenLineCap.Round, EndLineCap = PenLineCap.Round }, 0.05, ToleranceType.Absolute);

    private static Geometry Join(Geometry a, Geometry b, GeometryCombineMode mode) => Geometry.Combine(a, b, mode, null, 0.05, ToleranceType.Absolute);

    private static Geometry Leaf(bool midrib) =>
        midrib ? Join(Geometry.Parse(LeafData), Stroked(MidribData, 2.2), GeometryCombineMode.Exclude) : Geometry.Parse(LeafData);

    /// <summary>Single-color WPF geometry in a 16×16 box. The leaf's centre line is left out: it is lost at menu bar size.</summary>
    public static Geometry CreateGeometry()
    {
        var mark = Join(Join(Geometry.Parse(BodyData), Stroked(StemData, 5.5), GeometryCombineMode.Union), Leaf(false), GeometryCombineMode.Union).Clone();
        var fit = new TransformGroup();
        fit.Children.Add(new TranslateTransform(-CentreX, -CentreY));
        fit.Children.Add(new ScaleTransform(Fit, Fit));
        fit.Children.Add(new TranslateTransform(8, 8));
        mark.Transform = fit;
        mark.Freeze();
        return mark;
    }

    /// <summary>
    /// The full-colour app icon (an orange tile with a white mango), rendered at exactly <paramref name="size"/> pixels.
    /// It is drawn at four times the size and scaled down, so edges stay smooth at every size.
    /// </summary>
    public static Drawing.Bitmap CreateColorBitmap(int size) => Render(size, size, (dc, px) => DrawTile(dc, px));

    /// <summary>Just the mango (no tile) in full colour on a transparent background, for places such as the terminal's <c>info</c> command.</summary>
    public static Drawing.Bitmap CreateGlyphBitmap(int size) => Render(size, size, (dc, px) => DrawGlyphOnly(dc, px));

    /// <summary>The mango alone, stretched to a <paramref name="width"/> by <paramref name="height"/> grid whose pixels need not be square (terminal sub-cells are taller than wide).</summary>
    public static Drawing.Bitmap CreateGlyphBitmap(int width, int height, bool forLightBackground = false) => Render(width, height, (dc, px) => DrawGlyphOnly(dc, px, forLightBackground));

    private static Drawing.Bitmap Render(int width, int height, Action<DrawingContext, int> draw)
    {
        const int Supersample = 4;
        var big = RenderLayer(width * Supersample, height * Supersample, draw);

        var visual = new DrawingVisual();
        RenderOptions.SetBitmapScalingMode(visual, BitmapScalingMode.Fant);
        using (var dc = visual.RenderOpen()) dc.DrawImage(big, new Rect(0, 0, width, height));
        var small = new RenderTargetBitmap(width, height, 96, 96, PixelFormats.Pbgra32);
        small.Render(visual);

        var encoder = new PngBitmapEncoder();
        encoder.Frames.Add(BitmapFrame.Create(small));
        using var ms = new System.IO.MemoryStream();
        encoder.Save(ms);
        ms.Position = 0;
        using var decoded = new Drawing.Bitmap(ms);
        return new Drawing.Bitmap(decoded);   // detach from the stream
    }

    private static RenderTargetBitmap RenderLayer(int pxW, int pxH, Action<DrawingContext, int> draw)
    {
        var visual = new DrawingVisual();
        using (var dc = visual.RenderOpen())
        {
            dc.PushTransform(new ScaleTransform(pxW / 256.0, pxH / 256.0));
            draw(dc, Math.Min(pxW, pxH));
            dc.Pop();
        }
        var bmp = new RenderTargetBitmap(pxW, pxH, 96, 96, PixelFormats.Pbgra32);
        bmp.Render(visual);
        bmp.Freeze();
        return bmp;
    }

    /// <summary>A transform that puts the mark's grid in the middle of the 256-unit drawing square.</summary>
    private static Transform Place(double scale)
    {
        var place = new TransformGroup();
        place.Children.Add(new TranslateTransform(-CentreX, -CentreY));
        place.Children.Add(new ScaleTransform(scale, scale));
        place.Children.Add(new TranslateTransform(128, 128));
        return place;
    }

    private static void DrawMark(DrawingContext dc, Brush fruit, Brush stem, Brush leaf, bool midrib)
    {
        dc.DrawGeometry(stem, null, Stroked(StemData, 5.5));
        dc.DrawGeometry(fruit, null, Geometry.Parse(BodyData));
        dc.DrawGeometry(leaf, null, Leaf(midrib));
    }

    private static void DrawGlyphOnly(DrawingContext dc, int px, bool forLightBackground = false)
    {
        var fruit = new LinearGradientBrush(Color.FromRgb(0xFF, 0xCC, 0x34), Color.FromRgb(0xF3, 0x6A, 0x1C), new Point(0.25, 0), new Point(0.75, 1));
        var green = new SolidColorBrush(forLightBackground ? Color.FromRgb(0x1F, 0x7A, 0x3C) : Color.FromRgb(0x5C, 0xC4, 0x4C));
        dc.PushTransform(Place(2.35));   // the mark fills the square
        DrawMark(dc, fruit, green, green, false);
        dc.Pop();
    }

    private static void DrawTile(DrawingContext dc, int px)
    {
        bool small = px <= 32 * 4;
        var tile = new RectangleGeometry(new Rect(8, 8, 240, 240), 58, 58);

        // tile: yellow mango at the top to ripe orange at the bottom
        var fill = new LinearGradientBrush(Color.FromRgb(0xFF, 0xCC, 0x34), Color.FromRgb(0xF3, 0x6A, 0x1C), new Point(0.2, 0), new Point(0.8, 1));
        dc.DrawGeometry(fill, null, tile);

        // a white mango, centred; a little larger at small sizes so it stays readable
        dc.PushTransform(Place(small ? 1.8 : 1.68));
        DrawMark(dc, Brushes.White, Brushes.White, Brushes.White, !small);
        dc.Pop();
    }

    /// <summary>
    /// Gives a window the mango icon drawn at exactly the title-bar and Alt+Tab sizes for the display's scaling,
    /// so it is crisp instead of a stretched copy of the nearest stored size.
    /// </summary>
    public static void ApplyWindowIcon(Window window)
    {
        void Set()
        {
            var hwnd = new System.Windows.Interop.WindowInteropHelper(window).Handle;
            if (hwnd == IntPtr.Zero) return;
            uint dpi = GetDpiForWindow(hwnd);
            if (dpi == 0) dpi = 96;
            int small = Math.Max(16, GetSystemMetricsForDpi(49 /*SM_CXSMICON*/, dpi));
            int big = Math.Max(32, GetSystemMetricsForDpi(11 /*SM_CXICON*/, dpi));
            SendMessage(hwnd, 0x0080 /*WM_SETICON*/, (IntPtr)0, CreateIcon(small).Handle);
            SendMessage(hwnd, 0x0080, (IntPtr)1, CreateIcon(big).Handle);
        }
        if (new System.Windows.Interop.WindowInteropHelper(window).Handle != IntPtr.Zero) Set();
        else window.SourceInitialized += (_, _) => Set();
    }

    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr hwnd);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern int GetSystemMetricsForDpi(int index, uint dpi);
    [System.Runtime.InteropServices.DllImport("user32.dll")] private static extern IntPtr SendMessage(IntPtr hwnd, int msg, IntPtr wParam, IntPtr lParam);

    public static Drawing.Icon CreateIcon(int size = 32) => Drawing.Icon.FromHandle(CreateColorBitmap(size).GetHicon());
}
