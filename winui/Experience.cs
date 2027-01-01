using System.Text.Json;
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.Foundation;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private sealed record Kind(string Name, string Title);
    private sealed record Template(string Title, string Description, Figure[] Figures, double[]? Bounds);
    private sealed record Node(int Id, string Kind, string Text, int[] Fill, int[] Color, double Font);
    private sealed record Link(int Id, int From, int To, string Caption, int[] Color, bool Arrow, bool Elbow);
    private sealed record Ink(int Id, int[] Color, double Width);
    private sealed record Stroke(double[][] Points, int[]? Fill, int[] Color, double Width);
    private sealed record Lettering(double[] Rect, string Text, double Size, int[] Color);
    private sealed record Figure(int Id, double[] Rect, Stroke[] Paths, Lettering[] Lines);
    private sealed record Drawing(string Name, bool Dirty, bool Undo, bool Redo, int[] Selection, bool Paste, string? Destination,
        double[]? Bounds, int[]? ExportSize, Kind[] Kinds, Figure[] Figures, Node[] Nodes, Link[] Links, Ink[] Ink);

    private readonly JsonSerializerOptions drawingOptions = new() { PropertyNameCaseInsensitive = true };
    private readonly Grid paper = new() { Background = new SolidColorBrush(Colors.White) };
    private readonly Canvas world = new(), overlay = new() { IsHitTestVisible = false };
    private readonly CompositeTransform view = new();
    private readonly StackPanel inspector = new() { Spacing = 8 };
    private readonly ScrollViewer inspectorView = new();
    private readonly ContentControl editActions = new() { HorizontalContentAlignment = HorizontalAlignment.Stretch, IsTabStop = false };
    private readonly StackPanel templates = new() { Spacing = 12 };
    private readonly ComboBox tool = new(), addKind = new(), objects = new();
    private readonly CheckBox snap = new() { Content = "Snap to 20", IsChecked = true, MinWidth = 0 };
    private readonly ProgressRing progress = new() { Width = 36, Height = 36, IsHitTestVisible = false };
    private readonly TextBlock file = Caption("Opening canvas…"), summary = Heading("");
    private readonly TextBlock shapeCount = RustyUi.Cell("", true), linkCount = RustyUi.Cell("", true), strokeCount = RustyUi.Cell("", true);
    private readonly TextBlock location = new() { TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true };
    private readonly ComboBox png = new() { Header = "PNG resolution", ItemsSource = new[] { "1×", "2×", "3×", "4×" }, SelectedIndex = 1 };
    private readonly TextBlock exportSize = Caption("");
    private readonly Button zoomText = new() { Content = "100%", MinWidth = 68 };
    private readonly TextBlock hint = Caption("");
    private readonly Border empty = RustyUi.Empty("\uE929", "Blank drawing",
        "Choose Add shape and click to place it, draw with the pen, or start from Templates.");
    private readonly Button undo = IconButton("\uE7A7", "Undo"), redo = IconButton("\uE7A6", "Redo");
    private readonly TextBox penColor = new() { Header = "Pen color", Text = "#1A529E", MaxLength = 7 };
    private readonly NumberBox penWidth = Amount("Pen width", 3, 1, 32);
    private readonly Dictionary<int, Canvas> layers = [];
    private Drawing? drawing;
    private readonly HashSet<int> chosen = [];
    private int selected => chosen.Count == 1 ? chosen.First() : 0;
    private int connectFrom, anchorId;
    private bool busy, fitting = true, filling;
    private Func<bool>? pending;
    private bool Unapplied => pending?.Invoke() == true;
    private const string ApplyHint = "Apply changes (Ctrl+Enter) or reset the current object’s details first.";
    private uint? pointer;
    private string gesture = "";
    private Point start, pan;
    private Polyline? liveInk;
    private double scale = 1;
    private Figure? Selection => drawing?.Figures.FirstOrDefault(f => f.Id == selected);

    private static NumberBox Amount(string title, double value, double min, double max) =>
        new() { Header = title, Minimum = min, Maximum = max, Value = value, MinWidth = 80 };

    private static TextBlock Note(string text)
    {
        var note = Caption(text);
        note.TextWrapping = TextWrapping.Wrap;
        return note;
    }

    private static Button Click(string text, Action action)
    {
        var b = new Button { Content = text };
        b.Click += (_, _) => action();
        return b;
    }

    private void BuildPages()
    {
        CanClosePreviewAsync = async () => !busy && pointer == null && await Discard();
        ReceivePathsAsync = paths => ReviewDrawing(paths, true);
        WireCanvasCommands();
        var page = new Grid { RowSpacing = 10 };
        page.RowDefinitions.Add(new() { Height = GridLength.Auto });
        page.RowDefinitions.Add(new());
        page.RowDefinitions.Add(new() { Height = GridLength.Auto });
        AutomationProperties.SetName(tool, "Canvas tool");
        AutomationProperties.SetName(addKind, "Shape to place");
        AutomationProperties.SetName(paper, "Drawing canvas");
        foreach (string name in new[] { "Select", "Add shape", "Connect", "Pen", "Pan" }) tool.Items.Add(name);
        tool.SelectionChanged += (_, _) =>
        {
            if (filling) return;
            if (Unapplied)
            {
                filling = true;
                tool.SelectedIndex = 0;
                filling = false;
                Notify(ApplyHint);
                return;
            }
            CancelGesture();
            connectFrom = 0;
            addKind.IsEnabled = tool.SelectedIndex == 1;
            if (tool.SelectedIndex != 0) chosen.Clear();
            Details();
        };
        tool.SelectedIndex = 1;
        ToolTipService.SetToolTip(tool, "Select (V), add a shape, connect (C), draw (P) or pan");
        var zoomOut = IconButton("\uE71F", "Zoom out");
        var zoomIn = IconButton("\uE710", "Zoom in");
        zoomOut.Click += (_, _) => Zoom(1 / 1.2, Center);
        zoomIn.Click += (_, _) => Zoom(1.2, Center);
        var zoom = new StackPanel
        {
            Orientation = Orientation.Horizontal, Spacing = 4,
            Children = { zoomOut, zoomText, zoomIn, Click("Fit", Fit) }
        };
        var toolbar = RustyUi.Inset(RustyUi.Toolbar(tool, addKind, ArrangeMenu(), zoom, gridLines, snap, showDetails));
        toolbar.Padding = new(8, 6, 8, 6);
        page.Children.Add(toolbar);
        var body = new Grid();
        body.ColumnDefinitions.Add(new());
        body.ColumnDefinitions.Add(detailsColumn);
        body.RowDefinitions.Add(new());
        body.RowDefinitions.Add(new() { Height = new GridLength(0) });
        empty.RequestedTheme = ElementTheme.Light;
        empty.IsHitTestVisible = false;
        empty.VerticalAlignment = VerticalAlignment.Center;
        empty.HorizontalAlignment = HorizontalAlignment.Center;
        empty.MaxWidth = 340;
        empty.Margin = new(16);
        paper.Children.Add(gridLayer);
        paper.Children.Add(new Grid { RenderTransform = view, Children = { world, overlay } });
        paper.Children.Add(empty);
        paper.Children.Add(progress);
        paper.SizeChanged += (_, e) =>
        {
            paper.Clip = new RectangleGeometry { Rect = new Rect(0, 0, e.NewSize.Width, e.NewSize.Height) };
            if (fitting) Fit();
            else PaintGrid();
        };
        paper.PointerPressed += Pressed;
        paper.PointerMoved += Moved;
        paper.PointerExited += (_, _) => { if (pointer == null && connectFrom != 0) Mark(); };
        paper.PointerReleased += Released;
        paper.PointerCaptureLost += (_, _) => CancelGesture();
        paper.PointerCanceled += (_, _) => CancelGesture();
        paper.PointerWheelChanged += (_, e) =>
        {
            var p = e.GetCurrentPoint(paper);
            if (pointer == null) Zoom(p.Properties.MouseWheelDelta > 0 ? 1.2 : 1 / 1.2, p.Position);
            e.Handled = true;
        };
        canvasFocus.Content = paper;
        body.Children.Add(canvasFocus);
        AutomationProperties.SetName(objects, "Select an object");
        objects.PlaceholderText = "Select an object";
        objects.HorizontalAlignment = HorizontalAlignment.Stretch;
        objects.SelectionChanged += (_, _) =>
        {
            if (filling || drawing == null || objects.SelectedIndex < 0) return;
            if (Unapplied)
            {
                filling = true;
                objects.SelectedIndex = Array.FindIndex(drawing.Figures, f => f.Id == selected);
                filling = false;
                Notify(ApplyHint);
                return;
            }
            Select(drawing.Figures[objects.SelectedIndex].Id);
        };
        inspectorView.Content = new StackPanel { Spacing = 10, Padding = new(0, 0, 6, 0), Children = { objects, inspector } };
        var details = new Grid { Children = { inspectorView, editActions } };
        details.RowDefinitions.Add(new());
        details.RowDefinitions.Add(new() { Height = GridLength.Auto });
        Grid.SetRow(editActions, 1);
        var card = Card(details);
        card.Padding = new(12);
        void DockDetails(double width)
        {
            bool visible = showDetails.IsChecked == true;
            bool below = visible && width < 600;
            card.Visibility = ShowIf(visible);
            detailsColumn.Width = new GridLength(visible && !below ? Math.Clamp(width * .31, 256, 310) : 0);
            body.RowDefinitions[1].Height = below ? new GridLength(.85, GridUnitType.Star) : new GridLength(0);
            body.ColumnSpacing = visible && !below ? 12 : 0;
            body.RowSpacing = below ? 10 : 0;
            Grid.SetColumn(card, below ? 0 : 1);
            Grid.SetRow(card, below ? 1 : 0);
        }
        showDetails.Click += (_, _) =>
        {
            if (Unapplied) { showDetails.IsChecked = true; Notify(ApplyHint); return; }
            DockDetails(body.ActualWidth);
        };
        reveal = () => { showDetails.IsChecked = true; DockDetails(body.ActualWidth); };
        body.SizeChanged += (_, e) => DockDetails(e.NewSize.Width);
        Grid.SetColumn(card, 1);
        body.Children.Add(card);
        Grid.SetRow(body, 1);
        page.Children.Add(body);
        hint.TextWrapping = TextWrapping.Wrap;
        Grid.SetRow(hint, 2);
        page.Children.Add(hint);
        undo.Click += async (_, _) => await GuardAsync(() => History(false));
        redo.Click += async (_, _) => await GuardAsync(() => History(true));
        file.MaxWidth = 170;
        file.TextWrapping = TextWrapping.NoWrap;
        file.VerticalAlignment = VerticalAlignment.Center;
        AddPage("Canvas", "\uE929", page, EnsureDrawing, RustyUi.Toolbar(file, undo, redo,
            ActionButton("Open", Open), ActionButton("Save", SaveCurrent, true)));

        AddPage("Templates", "\uE8A9", new ScrollViewer { Content = templates }, LoadTemplates);
        png.SelectionChanged += (_, _) => DescribeExport();
        exportSize.TextWrapping = summary.TextWrapping = TextWrapping.Wrap;
        exportSize.VerticalAlignment = VerticalAlignment.Bottom;
        exportSize.Margin = new(0, 0, 0, 6);
        var project = Card(new StackPanel
        {
            Spacing = 12,
            Children =
            {
                summary, location,
                RustyUi.Inset(new StackPanel
                {
                    Spacing = 6,
                    Children =
                    {
                        RustyUi.Cells((Caption("Shapes"), 2), (shapeCount, 1)),
                        RustyUi.Cells((Caption("Connectors"), 2), (linkCount, 1)),
                        RustyUi.Cells((Caption("Ink strokes"), 2), (strokeCount, 1))
                    }
                }),
                Note("Save a .diagram project to keep editing. Image exports can’t be reopened as projects."),
                RustyUi.Toolbar(ActionButton("Save", SaveCurrent, true), ActionButton("Save as", () => Save("diagram")),
                    ActionButton("Open project", Open), ActionButton("New", () => NewDrawing(0)))
            }
        });
        var export = Card(new StackPanel
        {
            Spacing = 12,
            Children =
            {
                Heading("Export artwork"),
                Note("Whole drawing on white with a 24-unit border. Grid lines and selection handles are not included."),
                RustyUi.Cells((png, 1), (exportSize, 1.65)),
                RustyUi.Toolbar(ActionButton("Export PNG", () => Save("png", png.SelectedIndex + 1)),
                    ActionButton("Export SVG", () => Save("svg"))),
                Note("PNG supports 8,192 pixels per side and 32 megapixels. Use SVG for larger drawings or scalable text and shapes.")
            }
        });
        AddPage("Project & export", "\uE8B7", new ScrollViewer { Content = RustyUi.Pair(project, export, 700) }, EnsureDrawing);
    }

    private Task EnsureDrawing() => drawing == null && !busy ? Change(new { op = "state" }, true) : Task.CompletedTask;

    private async Task Change(object request, bool fit = false, bool replaceFields = false, bool keepSelection = false)
    {
        if (busy || pointer != null) throw new InvalidOperationException("Finish the current edit first.");
        if (!replaceFields && Unapplied) throw new InvalidOperationException(ApplyHint);
        busy = progress.IsActive = true;
        StopPreviewRequests();
        objects.IsEnabled = tool.IsEnabled = false;
        inspectorView.IsEnabled = editActions.IsEnabled = false;
        try
        {
            var state = (await CallAsync(request)).Deserialize<Drawing>(drawingOptions)
                ?? throw new InvalidOperationException("Drawing unavailable.");
            if (drawing == null)
            {
                addKind.ItemsSource = state.Kinds.Select(k => k.Title).ToArray();
                addKind.SelectedIndex = 0;
            }
            drawing = state;
            file.Text = (state.Dirty ? "● " : "") + state.Name;
            summary.Text = state.Dirty ? $"{state.Name} • Unsaved" : state.Name;
            shapeCount.Text = state.Nodes.Length.ToString("N0");
            linkCount.Text = state.Links.Length.ToString("N0");
            strokeCount.Text = state.Ink.Length.ToString("N0");
            location.Text = state.Destination ?? "Save as a new project to choose a location.";
            ToolTipService.SetToolTip(file, state.Destination ?? state.Name);
            DescribeExport();
            undo.IsEnabled = state.Undo;
            redo.IsEnabled = state.Redo;
            empty.Visibility = ShowIf(state.Bounds == null);
            filling = true;
            objects.ItemsSource = state.Figures.Select(f =>
                $"#{f.Id}   " + (state.Nodes.FirstOrDefault(n => n.Id == f.Id)?.Text.ReplaceLineEndings(" ")
                    ?? (state.Links.FirstOrDefault(l => l.Id == f.Id) is Link l ? $"{l.From} → {l.To}" : "Ink"))).ToArray();
            filling = false;
            Paint(state);
            if (!keepSelection)
            {
                chosen.Clear();
                chosen.UnionWith(state.Selection);
            }
            if (fit) Fit();
            Details();
        }
        finally
        {
            busy = progress.IsActive = false;
            editActions.IsEnabled = inspectorView.IsEnabled = tool.IsEnabled = true;
            objects.IsEnabled = drawing?.Figures.Length > 0;
        }
    }

    private async Task<bool> Discard() => (drawing?.Dirty != true && !Unapplied) || await ConfirmAsync("Discard unsaved drawing?",
        "Unsaved changes, unapplied details and the drawing’s undo history will be lost.", "Discard");

    private async Task Open()
    {
        if (await OpenFileAsync(".diagram") is string path) await ReviewDrawing([path], false);
    }

    private async Task ReviewDrawing(string[] paths, bool copy)
    {
        if (paths.Length != 1 || !LocalInputPaths(paths) || !paths[0].EndsWith(".diagram", StringComparison.OrdinalIgnoreCase))
            throw new InvalidOperationException("Open one .diagram project at a time.");
        if (busy || pointer != null || !await Discard()) return;
        await Change(new { op = "open", paths, discard = true, copy }, true, true);
        tool.SelectedIndex = 0;
        GoTo(0);
    }

    private async Task Save(string format, int scale = 1)
    {
        if (busy || pointer != null || drawing == null) return;
        if (Unapplied && applyFields != null) await applyFields();
        if (format != "diagram" && drawing.Bounds == null) throw new InvalidOperationException("Add a shape or stroke before exporting.");
        if (format == "png" && !DescribeExport()) throw new InvalidOperationException(exportSize.Text);
        var path = await SaveFileAsync(System.IO.Path.GetFileNameWithoutExtension(drawing.Name), "." + format);
        if (path == null) return;
        if (!LocalInputPaths([path])) throw new InvalidOperationException("Choose a file on a local drive.");
        bool replace = File.Exists(path);
        if (replace && new FileInfo(path).Length > 0 && !await ConfirmAsync("Replace existing file?", path, "Replace")) return;
        await Change(new { op = "save", path, format, scale, replace }, keepSelection: true);
        Notify($"Saved {System.IO.Path.GetFileName(path)}.", InfoBarSeverity.Success);
    }

    private static SolidColorBrush Brush(int[] c) => new(Windows.UI.Color.FromArgb(255, (byte)c[0], (byte)c[1], (byte)c[2]));
    private static string Hex(int[] c) => $"#{c[0]:X2}{c[1]:X2}{c[2]:X2}";
    private static int[] Rgb(TextBox box)
    {
        string value = box.Text.Trim().TrimStart('#');
        if (value.Length != 6 || !value.All(Uri.IsHexDigit)) throw new InvalidOperationException("Use a six-digit color, such as #215990.");
        return [Convert.ToInt32(value[..2], 16), Convert.ToInt32(value[2..4], 16), Convert.ToInt32(value[4..], 16)];
    }

    private static void Place(Canvas canvas, FrameworkElement element, double[] rect)
    {
        Canvas.SetLeft(element, rect[0]);
        Canvas.SetTop(element, rect[1]);
        element.Width = rect[2];
        element.Height = rect[3];
        canvas.Children.Add(element);
    }

    private void Paint(Drawing state)
    {
        world.Children.Clear();
        layers.Clear();
        liveFigures.Clear();
        connectorIds = state.Links.Select(l => l.Id).ToHashSet();
        foreach (var f in state.Figures)
        {
            var layer = new Canvas();
            layers[f.Id] = layer;
            world.Children.Add(layer);
            PaintFigure(layer, f);
        }
    }

    private static void PaintFigure(Canvas layer, Figure f)
    {
        layer.Children.Clear();
        if (f.Paths.Length == 0) Place(layer, new Rectangle { Tag = f.Id, Fill = new SolidColorBrush(Colors.Transparent) }, f.Rect);
        foreach (var path in f.Paths)
        {
            PointCollection Points()
            {
                var points = new PointCollection();
                foreach (var pair in path.Points) points.Add(new(pair[0], pair[1]));
                return points;
            }
            Shape shape;
            if (path.Fill != null) shape = new Polygon { Points = Points(), Fill = Brush(path.Fill) };
            else
            {
                layer.Children.Add(new Polyline { Points = Points(), Tag = f.Id, Stroke = new SolidColorBrush(Colors.Transparent), StrokeThickness = path.Width + 10 });
                shape = new Polyline { Points = Points() };
            }
            shape.Stroke = Brush(path.Color);
            shape.StrokeThickness = path.Width;
            shape.StrokeLineJoin = PenLineJoin.Round;
            shape.StrokeStartLineCap = shape.StrokeEndLineCap = PenLineCap.Round;
            shape.Tag = f.Id;
            layer.Children.Add(shape);
        }
        foreach (var text in f.Lines)
        {
            Place(layer, new TextBlock
            {
                Tag = f.Id, Foreground = Brush(text.Color), FontSize = text.Size, Text = text.Text,
                TextAlignment = TextAlignment.Center, TextTrimming = TextTrimming.CharacterEllipsis,
                IsTextScaleFactorEnabled = false, LineHeight = text.Rect[3], LineStackingStrategy = LineStackingStrategy.BlockLineHeight
            }, text.Rect);
        }
    }

    private void Select(int id)
    {
        tool.SelectedIndex = 0;
        chosen.Clear();
        if (id != 0) chosen.Add(id);
        Details();
    }

    private void Details()
    {
        RestoreFigures();
        pending = null;
        editLabel = null;
        applyFields = null;
        inspector.Children.Clear();
        editActions.Content = null;
        if (inspectorView.IsLoaded) inspectorView.ChangeView(null, 0, null, true);
        filling = true;
        objects.SelectedIndex = drawing == null ? -1 : Array.FindIndex(drawing.Figures, f => f.Id == selected);
        filling = false;
        Mark();
        hint.Text = tool.SelectedIndex switch
        {
            1 => "Choose a shape and click to place it. Drag a shape to move it or its blue corner to resize.",
            2 => connectFrom == 0 ? "Click two shapes or drag between them." : $"From #{connectFrom} • Choose a different shape to connect.",
            3 => "Drag to draw. Switch to Select to move a stroke or change its color.",
            4 => "Drag to pan. Use the wheel to zoom around the pointer.",
            _ => "Shift-click to toggle. Drag empty space to select a group. Double-click a label to edit. Esc cancels."
        };
        if (tool.SelectedIndex == 3)
        {
            inspector.Children.Add(Label("Pen"));
            inspector.Children.Add(penColor);
            inspector.Children.Add(Palette(penColor));
            inspector.Children.Add(penWidthPanel ??= WidthSlider(penWidth));
            return;
        }
        if (tool.SelectedIndex == 2)
        {
            inspector.Children.Add(Label(connectFrom == 0 ? "Connector" : $"From #{connectFrom}"));
            inspector.Children.Add(drawArrow);
            inspector.Children.Add(drawElbow);
            return;
        }
        if (drawing == null || Selection is not Figure current || tool.SelectedIndex != 0)
        {
            if (chosen.Count > 1)
            {
                inspector.Children.Add(Label($"{chosen.Count} objects"));
                inspector.Children.Add(new TextBlock { Text = "Drag a selected shape or ink stroke to move the group. Internal connectors are copied too.", TextWrapping = TextWrapping.Wrap });
                SelectionActions();
                return;
            }
            if (drawing?.Paste == true) inspector.Children.Add(ActionButton("Paste copy", Paste));
            inspector.Children.Add(Label("Shape library"));
            if (drawing != null)
            {
                inspector.Children.Add(RustyUi.Tiles(drawing.Kinds.Select((shape, index) =>
                {
                    var button = Click(shape.Title, () => { addKind.SelectedIndex = index; tool.SelectedIndex = 1; });
                    button.Content = new TextBlock { Text = shape.Title, TextWrapping = TextWrapping.Wrap };
                    button.HorizontalAlignment = HorizontalAlignment.Stretch;
                    button.Padding = new(5, 6, 5, 6);
                    AutomationProperties.SetName(button, $"Place {shape.Title}");
                    return button;
                }), 102, 2));
            }
            inspector.Children.Add(Click("Templates", () => GoTo(1)));
            return;
        }
        int id = selected;
        var node = drawing.Nodes.FirstOrDefault(n => n.Id == id);
        var link = drawing.Links.FirstOrDefault(l => l.Id == id);
        var stroke = drawing.Ink.FirstOrDefault(i => i.Id == id);
        var color = new TextBox { Header = node != null ? "Outline / text" : link != null ? "Line / label" : "Stroke", Text = Hex(node?.Color ?? link?.Color ?? stroke!.Color), MaxLength = 7 };
        var label = new TextBox
        {
            Header = "Label", AcceptsReturn = node != null, Text = node?.Text ?? link?.Caption ?? "",
            TextWrapping = TextWrapping.Wrap, MaxLength = node != null ? 1024 : 80, MaxHeight = 112
        };
        string oldText = label.Text.ReplaceLineEndings(), oldColor = color.Text;
        bool TextChanged() => label.Text.ReplaceLineEndings() != oldText || color.Text != oldColor;
        if (stroke == null) { editLabel = label; inspector.Children.Add(label); }
        if (node != null)
        {
            var kinds = drawing.Kinds;
            var kind = new ComboBox
            {
                Header = "Shape", ItemsSource = kinds.Select(k => k.Title).ToArray(),
                SelectedIndex = Array.FindIndex(kinds, k => k.Name == node.Kind)
            };
            var font = Amount("Font size", node.Font, 8, 80);
            var width = Amount("Width", current.Rect[2], 52, 3000);
            var height = Amount("Height", current.Rect[3], 32, 3000);
            kind.HorizontalAlignment = HorizontalAlignment.Stretch;
            var fill = new TextBox { Header = "Fill", Text = Hex(node.Fill), MaxLength = 7 };
            pending = () => TextChanged() || fill.Text != Hex(node.Fill) || font.Value != node.Font ||
                width.Value != current.Rect[2] || height.Value != current.Rect[3] ||
                kind.SelectedIndex < 0 || kinds[kind.SelectedIndex].Name != node.Kind;
            inspector.Children.Add(RustyUi.Cells((kind, 1.55), (font, 1)));
            inspector.Children.Add(RustyUi.Cells((width, 1), (height, 1)));
            var swatches = Palette(fill);
            void ShowFill()
            {
                bool visible = kind.SelectedIndex >= 0 && kinds[kind.SelectedIndex].Name != "Text";
                fill.Visibility = swatches.Visibility = ShowIf(visible);
            }
            kind.SelectionChanged += (_, _) => ShowFill();
            ShowFill();
            inspector.Children.Add(fill);
            inspector.Children.Add(swatches);
            inspector.Children.Add(color);
            inspector.Children.Add(Palette(color));
            EditFields(() => new
            {
                op = "shape", id, kind = kind.SelectedIndex < 0 ? throw new InvalidOperationException("Choose a shape.") : kinds[kind.SelectedIndex].Name,
                text = label.Text.ReplaceLineEndings("\n"), font = Value(font), width = Value(width), height = Value(height),
                fill = Rgb(fill), color = Rgb(color)
            }, label, kind, font, width, height, fill, color);
            inspector.Children.Add(RustyUi.Toolbar(ActionButton("To front", () => Change(new { op = "layer", id, front = true })),
                ActionButton("To back", () => Change(new { op = "layer", id, front = false }))));
        }
        else if (link != null)
        {
            var arrow = new CheckBox { Content = "Arrowhead", IsChecked = link.Arrow };
            var elbow = new CheckBox { Content = "Right angles", IsChecked = link.Elbow };
            var reverse = new CheckBox { Content = $"Reverse {link.From} → {link.To}" };
            pending = () => TextChanged() || arrow.IsChecked != link.Arrow || elbow.IsChecked != link.Elbow || reverse.IsChecked == true;
            inspector.Children.Add(color);
            inspector.Children.Add(Palette(color));
            inspector.Children.Add(arrow);
            inspector.Children.Add(elbow);
            inspector.Children.Add(reverse);
            EditFields(() => new
            {
                op = "connector", id, color = Rgb(color), text = label.Text,
                arrow = arrow.IsChecked == true, elbow = elbow.IsChecked == true, reverse = reverse.IsChecked == true
            }, label, color, arrow, elbow, reverse);
        }
        else if (stroke != null)
        {
            var width = Amount("Pen width", stroke.Width, 1, 32);
            pending = () => TextChanged() || width.Value != stroke.Width;
            inspector.Children.Add(color);
            inspector.Children.Add(Palette(color));
            inspector.Children.Add(WidthSlider(width));
            EditFields(() => new { op = "ink", id, width = Value(width), color = Rgb(color) }, width, color);
        }
        SelectionActions();
    }

    private Point Center => new(paper.ActualWidth / 2, paper.ActualHeight / 2);
    private Point ToWorld(Point p) => new((p.X - view.TranslateX) / scale, (p.Y - view.TranslateY) / scale);
    private double Snap(double n) => snap.IsChecked == true ? Math.Round(n / 20) * 20 : n;
    private void Fit()
    {
        fitting = true;
        var r = drawing?.Bounds ?? [0, 0, 0, 0];
        scale = r[2] <= 0 || r[3] <= 0 ? 1 : Math.Clamp(Math.Min(
            Math.Max(100, paper.ActualWidth - 64) / r[2], Math.Max(100, paper.ActualHeight - 64) / r[3]), 0.001, 2);
        Transform(Center.X - (r[0] + r[2] / 2) * scale, Center.Y - (r[1] + r[3] / 2) * scale);
    }

    private void Zoom(double factor, Point p)
    {
        fitting = false;
        Point anchor = ToWorld(p);
        scale = Math.Clamp(scale * factor, 0.001, 5);
        Transform(p.X - anchor.X * scale, p.Y - anchor.Y * scale);
    }

    private void Transform(double x, double y)
    {
        view.ScaleX = view.ScaleY = scale;
        view.TranslateX = x;
        view.TranslateY = y;
        zoomText.Content = $"{scale * 100:0.#}%";
        AutomationProperties.SetName(zoomText, $"Zoom {zoomText.Content}. Reset to 100%");
        PaintGrid();
        Mark();
    }

    private void Mark(double dx = 0, double dy = 0)
    {
        overlay.Children.Clear();
        if (drawing == null || chosen.Count == 0) return;
        double grip = 10 / scale, margin = 4 / scale;
        bool resize = gesture == "resize";
        var blue = new SolidColorBrush(Colors.DodgerBlue);
        foreach (var original in drawing.Figures.Where(f => chosen.Contains(f.Id)))
        {
            var f = liveFigures.GetValueOrDefault(original.Id, original);
            if (connectorIds.Contains(f.Id))
            {
                foreach (var p in f.Paths[0].Points)
                    Place(overlay, new Ellipse { Fill = blue }, [p[0] - margin, p[1] - margin, margin * 2, margin * 2]);
                continue;
            }
            var r = resize ? original.Rect : f.Rect;
            double x = r[0] + (resize ? 0 : dx), y = r[1] + (resize ? 0 : dy);
            double w = resize ? Math.Clamp(r[2] + dx, 52, 3000) : r[2];
            double h = resize ? Math.Clamp(r[3] + dy, 32, 3000) : r[3];
            Place(overlay, new Rectangle { StrokeThickness = 1.5 / scale, Stroke = blue },
                [x - margin, y - margin, w + 2 * margin, h + 2 * margin]);
            if (tool.SelectedIndex == 0 && selected == f.Id && drawing.Nodes.Any(n => n.Id == f.Id))
                Place(overlay, new Rectangle { Fill = blue }, [x + w, y + h, grip, grip]);
        }
    }

    private async void Pressed(object sender, PointerRoutedEventArgs e)
    {
        if (busy || pointer != null || drawing == null) return;
        var p = e.GetCurrentPoint(paper);
        var at = ToWorld(p.Position);
        int id = (e.OriginalSource as FrameworkElement)?.Tag is int target ? target : 0;
        canvasFocus.Focus(FocusState.Pointer);
        e.Handled = true;
        if (tool.SelectedIndex == 4 || Down(Windows.System.VirtualKey.Space) || p.Properties.IsRightButtonPressed || p.Properties.IsMiddleButtonPressed)
        {
            gesture = "pan";
            pan = new(view.TranslateX, view.TranslateY);
        }
        else if (Unapplied) { Notify(ApplyHint); return; }
        else if (tool.SelectedIndex == 1 && addKind.SelectedIndex >= 0)
        {
            var kind = drawing.Kinds[addKind.SelectedIndex].Name;
            tool.SelectedIndex = 0;
            await GuardAsync(async () =>
            {
                await Change(new { op = "add", at = new[] { Snap(at.X), Snap(at.Y) }, kind });
                FocusLabel();
            });
            return;
        }
        else if (tool.SelectedIndex == 2)
        {
            if (!drawing.Nodes.Any(n => n.Id == id)) { connectFrom = 0; chosen.Clear(); Details(); return; }
            if (connectFrom == 0) connectFrom = id;
            chosen.Clear();
            chosen.Add(connectFrom);
            gesture = "connect";
            Details();
        }
        else if (tool.SelectedIndex == 3)
        {
            if (!double.IsFinite(penWidth.Value)) { Notify("Enter a pen width.", InfoBarSeverity.Warning); return; }
            try { liveInk = new() { Stroke = Brush(Rgb(penColor)), StrokeThickness = penWidth.Value, StrokeLineJoin = PenLineJoin.Round, Points = new() }; }
            catch (Exception error) when (error is ArgumentException or InvalidOperationException) { Notify(error.Message, InfoBarSeverity.Warning); return; }
            gesture = "pen";
            liveInk.Points.Add(at);
            overlay.Children.Clear();
            overlay.Children.Add(liveInk);
        }
        else
        {
            if (Selection is Figure f && drawing.Nodes.Any(n => n.Id == f.Id)
                && Math.Abs(at.X - f.Rect[0] - f.Rect[2] - 5 / scale) <= 10 / scale
                && Math.Abs(at.Y - f.Rect[1] - f.Rect[3] - 5 / scale) <= 10 / scale)
                gesture = "resize";
            else
            {
                bool extend = Down(Windows.System.VirtualKey.Shift);
                if (id == 0)
                {
                    if (!extend) chosen.Clear();
                    marqueeBase = new(chosen);
                    gesture = "marquee";
                    Details();
                }
                else
                {
                    if (extend && !chosen.Add(id)) { chosen.Remove(id); Details(); return; }
                    if (!chosen.Contains(id)) Select(id);
                    else Details();
                    if (drawing.Links.Any(l => l.Id == id) && !Movable()) return;
                    gesture = "move";
                    linkedMove = drawing.Links.Any(l => chosen.Contains(l.From) || chosen.Contains(l.To));
                }
            }
        }
        anchorId = id;
        start = p.Position;
        if (paper.CapturePointer(e.Pointer)) pointer = e.Pointer.PointerId;
        else CancelGesture();
    }

    private void Moved(object sender, PointerRoutedEventArgs e)
    {
        if (pointer == null && connectFrom != 0 && tool.SelectedIndex == 2)
        {
            ShowGesture(ToWorld(e.GetCurrentPoint(paper).Position));
            return;
        }
        if (pointer != e.Pointer.PointerId) return;
        Point p = e.GetCurrentPoint(paper).Position;
        double dx = p.X - start.X, dy = p.Y - start.Y;
        switch (gesture)
        {
            case "pan":
                fitting = false;
                Transform(pan.X + dx, pan.Y + dy);
                break;
            case "pen":
                if (liveInk is { Points.Count: < 99999 })
                {
                    var last = liveInk.Points[^1];
                    var next = ToWorld(p);
                    if (Math.Pow(next.X - last.X, 2) + Math.Pow(next.Y - last.Y, 2) >= 2.25 / (scale * scale))
                        liveInk.Points.Add(next);
                }
                break;
            case "connect":
            case "marquee":
                ShowGesture(ToWorld(p));
                break;
            default:
                (dx, dy) = Translation(p);
                if (gesture == "move")
                {
                    foreach (int id in chosen)
                        if (layers.TryGetValue(id, out var layer) && !connectorIds.Contains(id))
                            layer.RenderTransform = new TranslateTransform { X = dx, Y = dy };
                    if (linkedMove) PreviewFigures(new { op = "group", action = "move", ids = chosen.ToArray(), delta = new[] { dx, dy } });
                }
                else if (gesture == "resize" && Selection is Figure f)
                    PreviewFigures(ResizeCommand(f, dx, dy));
                previewOffset = new(dx, dy);
                Mark(dx, dy);
                break;
        }
    }

    private async void Released(object sender, PointerRoutedEventArgs e)
    {
        if (pointer != e.Pointer.PointerId) return;
        Point p = e.GetCurrentPoint(paper).Position;
        var (dx, dy) = Translation(p);
        var from = ToWorld(start);
        var end = ToWorld(p);
        string mode = gesture;
        var ink = liveInk;
        CancelGesture();
        paper.ReleasePointerCapture(e.Pointer);
        await GuardAsync(async () =>
        {
            if (mode == "marquee")
                await Change(new { op = "enclose", start = new[] { from.X, from.Y }, end = new[] { end.X, end.Y }, ids = chosen.ToArray() });
            else if (mode == "connect")
            {
                int source = connectFrom;
                var hit = await CallAsync(new { op = "target", at = new[] { end.X, end.Y } });
                if (source == 0 || source != connectFrom || hit.GetProperty("id").ValueKind != JsonValueKind.Number) return;
                int to = hit.GetProperty("id").GetInt32();
                if (to == source) return;
                tool.SelectedIndex = 0;
                await Change(new { op = "connect", from = source, to, arrow = drawArrow.IsChecked == true, elbow = drawElbow.IsChecked == true });
            }
            else if (mode == "pen" && ink != null)
            {
                var points = ink.Points.Select(v => new[] { (double)v.X, v.Y }).ToList();
                points.Add([from == end && points.Count == 1 ? end.X + 0.1 : end.X, end.Y]);
                await Change(new { op = "draw", points, width = penWidth.Value, color = Rgb(penColor) });
            }
            else if (dx != 0 || dy != 0)
            {
                if (mode == "move") await Group("move", dx, dy);
                if (mode == "resize" && Selection is Figure f) await Change(ResizeCommand(f, dx, dy));
            }
        });
    }

    private void CancelGesture()
    {
        if (gesture is "move" or "resize") RestoreFigures();
        if (marqueeBase != null)
        {
            chosen.Clear();
            chosen.UnionWith(marqueeBase);
            marqueeBase = null;
        }
        previewOffset = default;
        pointer = null;
        liveInk = null;
        gesture = "";
        foreach (int id in chosen)
            if (layers.TryGetValue(id, out var layer)) layer.RenderTransform = null;
        Mark();
    }
}
