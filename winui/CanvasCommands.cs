using System.Text.Json;
using Microsoft.UI;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Shapes;
using Windows.ApplicationModel.DataTransfer;
using Windows.Foundation;
using Windows.Storage;
using Windows.System;
using Windows.UI.Core;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private readonly Canvas gridLayer = new() { IsHitTestVisible = false };
    private readonly CheckBox gridLines = new() { Content = "Grid", IsChecked = true, MinWidth = 0 };
    private readonly CheckBox drawArrow = new() { Content = "Arrowhead", IsChecked = true }, drawElbow = new() { Content = "Right angles" };
    private readonly ToggleButton showDetails = new() { Content = "Details", IsChecked = true };
    private readonly ColumnDefinition detailsColumn = new() { Width = new GridLength(240) };
    private readonly ContentControl canvasFocus = new()
    {
        IsTabStop = true, UseSystemFocusVisuals = true, VerticalContentAlignment = VerticalAlignment.Stretch,
        HorizontalContentAlignment = HorizontalAlignment.Stretch
    };
    private TextBox? editLabel;
    private Func<Task>? applyFields;
    private Action? reveal;
    private bool loadingTemplates;

    private async Task LoadTemplates()
    {
        if (loadingTemplates || templates.Children.Count != 0) return;
        loadingTemplates = true;
        try
        {
            var gallery = (await CallAsync(new { op = "templates" })).Deserialize<Template[]>(drawingOptions)
                ?? throw new InvalidOperationException("Templates unavailable.");
            templates.Children.Add(Note("Choose a template to start a new editable drawing. Your current file stays on disk."));
            var choices = new List<FrameworkElement>();
            foreach (var (item, index) in gallery.Select((item, index) => (item, index)))
            {
                var thumbnail = new Canvas
                {
                    Width = 264, Height = 150, Background = new SolidColorBrush(Colors.White),
                    IsHitTestVisible = false
                };
                if (item.Bounds is double[] bounds)
                {
                    double ratio = Math.Min((thumbnail.Width - 16) / bounds[2], (thumbnail.Height - 16) / bounds[3]);
                    var sample = new Canvas
                    {
                        RenderTransform = new CompositeTransform
                        {
                            ScaleX = ratio, ScaleY = ratio,
                            TranslateX = thumbnail.Width / 2 - (bounds[0] + bounds[2] / 2) * ratio,
                            TranslateY = thumbnail.Height / 2 - (bounds[1] + bounds[3] / 2) * ratio
                        }
                    };
                    foreach (var figure in item.Figures)
                    {
                        var layer = new Canvas();
                        PaintFigure(layer, figure);
                        sample.Children.Add(layer);
                    }
                    thumbnail.Children.Add(sample);
                }
                FrameworkElement image = item.Bounds == null
                    ? RustyUi.Inset(new FontIcon { Glyph = "\uE710", FontSize = 30 })
                    : new Viewbox { Child = thumbnail };
                image.Height = 144;
                var start = ActionButton("", () => NewDrawing(index));
                start.Padding = new(12);
                start.HorizontalAlignment = start.HorizontalContentAlignment = HorizontalAlignment.Stretch;
                start.VerticalAlignment = VerticalAlignment.Stretch;
                start.VerticalContentAlignment = VerticalAlignment.Top;
                start.Content = new StackPanel
                {
                    Spacing = 8,
                    Children = { image, Label(item.Title), Note(item.Description) }
                };
                AutomationProperties.SetName(start, $"Start with {item.Title}. {item.Description}");
                ToolTipService.SetToolTip(start, $"Use {item.Title}");
                choices.Add(start);
            }
            templates.Children.Add(RustyUi.Tiles(choices, 258, 4));
        }
        finally { loadingTemplates = false; }
    }

    private bool DescribeExport()
    {
        if (drawing?.ExportSize is not [int width, int height] || png.SelectedIndex < 0)
        {
            exportSize.Text = "Add a shape or stroke and choose a resolution to export.";
            return false;
        }
        width *= png.SelectedIndex + 1;
        height *= png.SelectedIndex + 1;
        bool fits = width <= 8192 && height <= 8192 && (long)width * height <= 32_000_000;
        exportSize.Text = $"{width:N0} × {height:N0} px" + (fits ? "" : " is too large for PNG. Choose a lower resolution or SVG.");
        return fits;
    }

    private async Task SaveCurrent()
    {
        if (busy || pointer != null || drawing == null) return;
        if (Unapplied && applyFields != null) await applyFields();
        if (drawing.Destination == null) { await Save("diagram"); return; }
        if (!drawing.Dirty) { Notify("The project is up to date."); return; }
        await Change(new { op = "save_current" }, keepSelection: true);
        Notify($"Saved {drawing.Name}.", InfoBarSeverity.Success);
    }

    private Task History(bool forward)
    {
        if (busy || pointer != null) return Task.CompletedTask;
        tool.SelectedIndex = 0;
        return Change(new { op = forward ? "redo" : "undo" });
    }

    private async Task NewDrawing(int template)
    {
        if (busy || pointer != null || !await Discard()) return;
        await Change(new { op = "new", template, discard = true }, true, true);
        tool.SelectedIndex = template == 0 ? 1 : 0;
        GoTo(0);
    }

    private void WireCanvasCommands()
    {
        AutomationProperties.SetName(canvasFocus, "Drawing canvas. Press V to select, C to connect, P to draw or F to fit.");
        ToolTipService.SetToolTip(zoomText, "Reset to 100%");
        zoomText.Click += (_, _) => Zoom(1 / scale, Center);
        gridLines.Click += (_, _) => PaintGrid();
        paper.DoubleTapped += (_, _) => { if (tool.SelectedIndex == 0 && !busy) FocusLabel(); };
        Root.PreviewKeyDown += DrawingKeys;
        AddAccelerator(VirtualKey.N, VirtualKeyModifiers.Control, async () => await GuardAsync(() => NewDrawing(0)));
        AddAccelerator(VirtualKey.O, VirtualKeyModifiers.Control, async () => await GuardAsync(Open));
        AddAccelerator(VirtualKey.S, VirtualKeyModifiers.Control, async () => await GuardAsync(SaveCurrent));
        AddAccelerator(VirtualKey.S, VirtualKeyModifiers.Control | VirtualKeyModifiers.Shift, async () => await GuardAsync(() => Save("diagram")));
        Root.AllowDrop = true;
        Root.DragOver += (_, e) =>
        {
            if (e.DataView.Contains(StandardDataFormats.StorageItems)) e.AcceptedOperation = DataPackageOperation.Copy;
        };
        Root.Drop += async (_, e) =>
        {
            if (!e.DataView.Contains(StandardDataFormats.StorageItems)) return;
            var deferral = e.GetDeferral();
            try
            {
                await GuardAsync(async () =>
                {
                    var items = await e.DataView.GetStorageItemsAsync();
                    if (items.Count != 1 || items[0] is not StorageFile item)
                        throw new InvalidOperationException("Drop one local .diagram file.");
                    await ReviewDrawing([item.Path], true);
                });
            }
            finally { deferral.Complete(); }
        };
    }

    private static bool Down(VirtualKey key) =>
        (InputKeyboardSource.GetKeyStateForCurrentThread(key) & CoreVirtualKeyStates.Down) != 0;

    private void FocusLabel()
    {
        if (editLabel == null) return;
        reveal?.Invoke();
        editLabel.Focus(FocusState.Programmatic);
        editLabel.SelectAll();
    }

    private async void DrawingKeys(object sender, KeyRoutedEventArgs e)
    {
        if (hostIndex != 0 || hostDialog || hostCheckingClose || hostClosing || busy || drawing == null || Down(VirtualKey.Menu)) return;
        bool ctrl = Down(VirtualKey.Control), shift = Down(VirtualKey.Shift);
        if (ctrl && e.Key == VirtualKey.Enter && applyFields != null)
        {
            e.Handled = true;
            await GuardAsync(applyFields);
            return;
        }
        if (FocusManager.GetFocusedElement(Root.XamlRoot) is TextBox or NumberBox or ComboBox) return;
        if (e.Key == VirtualKey.Escape)
        {
            CancelGesture();
            paper.ReleasePointerCaptures();
            connectFrom = 0;
            if (!Unapplied) { tool.SelectedIndex = 0; Details(); }
            e.Handled = true;
            return;
        }
        if (pointer != null || Unapplied) return;
        double step = shift ? 20 : 1;
        Func<Task>? action = (ctrl, e.Key) switch
        {
            (true, VirtualKey.A) => () =>
            {
                tool.SelectedIndex = 0;
                chosen.UnionWith(drawing.Figures.Select(f => f.Id));
                Details();
                return Task.CompletedTask;
            },
            (true, VirtualKey.C) => () => Group("copy"),
            (true, VirtualKey.V) => Paste,
            (true, VirtualKey.D) => () => Group("duplicate"),
            (true, VirtualKey.Z) => () => History(shift),
            (true, VirtualKey.Y) => () => History(true),
            (false, VirtualKey.Delete or VirtualKey.Back) when chosen.Count > 0 => () => Group("delete"),
            (false, VirtualKey.Left) when chosen.Count > 0 => () => Group("move", -step, 0),
            (false, VirtualKey.Right) when chosen.Count > 0 => () => Group("move", step, 0),
            (false, VirtualKey.Up) when chosen.Count > 0 => () => Group("move", 0, -step),
            (false, VirtualKey.Down) when chosen.Count > 0 => () => Group("move", 0, step),
            _ => null
        };
        if (action != null)
        {
            e.Handled = true;
            await GuardAsync(action);
        }
        else if (!ctrl)
        {
            switch (e.Key)
            {
                case VirtualKey.V: tool.SelectedIndex = 0; break;
                case VirtualKey.C: tool.SelectedIndex = 2; break;
                case VirtualKey.P: tool.SelectedIndex = 3; break;
                case VirtualKey.F: Fit(); break;
                case VirtualKey.F2: FocusLabel(); break;
                default: return;
            }
            e.Handled = true;
        }
    }

    private Task Group(string action, double x = 0, double y = 0) =>
        Change(new { op = "group", action, ids = chosen.ToArray(), delta = new[] { x, y } });

    private Task Paste()
    {
        tool.SelectedIndex = 0;
        return Change(new { op = "paste" });
    }

    private void SelectionActions()
    {
        var actions = new List<UIElement>
        {
            ActionButton("Copy", () => Group("copy")),
            ActionButton("Duplicate", () => Group("duplicate"))
        };
        if (drawing?.Paste == true) actions.Add(ActionButton("Paste copy", Paste));
        actions.Add(ActionButton("Delete", () => Group("delete")));
        inspector.Children.Add(RustyUi.Toolbar([.. actions]));
    }

    private DropDownButton ArrangeMenu()
    {
        var menu = new MenuFlyout();
        foreach (string layout in new[] { "Grid", "Down", "Across" })
        {
            var option = new MenuFlyoutItem { Text = layout == "Grid" ? layout : "Flow " + layout.ToLowerInvariant() };
            option.Click += async (_, _) => await GuardAsync(async () =>
            {
                if (pointer != null || busy) return;
                tool.SelectedIndex = 0;
                await Change(new { op = "arrange", layout }, true, keepSelection: true);
            });
            menu.Items.Add(option);
        }
        return new DropDownButton { Content = "Arrange", Flyout = menu };
    }

    private static StackPanel Palette(TextBox field)
    {
        var colors = new StackPanel { Orientation = Orientation.Horizontal, Spacing = 3 };
        foreach (var hex in new[] { "#ADF1E1", "#C1E0FF", "#DCD3FF", "#FFC4D1", "#FFE79E", "#FFFFFF", "#213652" })
        {
            var button = new Button
            {
                Width = 22, Height = 24, Padding = new(0),
                Background = Brush([Convert.ToInt32(hex[1..3], 16), Convert.ToInt32(hex[3..5], 16), Convert.ToInt32(hex[5..], 16)])
            };
            AutomationProperties.SetName(button, $"Use {hex} for {field.Header}");
            ToolTipService.SetToolTip(button, hex);
            button.Click += (_, _) => field.Text = hex;
            colors.Children.Add(button);
        }
        var custom = IconButton("\uE790", "Custom color");
        custom.Width = 26;
        custom.Click += (_, _) =>
        {
            var picker = new ColorPicker { IsAlphaEnabled = false, IsAlphaSliderVisible = false };
            try { picker.Color = Brush(Rgb(field)).Color; }
            catch (InvalidOperationException) { picker.Color = Colors.Black; }
            picker.ColorChanged += (_, e) => field.Text = $"#{e.NewColor.R:X2}{e.NewColor.G:X2}{e.NewColor.B:X2}";
            new Flyout { Content = picker }.ShowAt(custom);
        };
        colors.Children.Add(custom);
        return colors;
    }

    private void PaintGrid()
    {
        gridLayer.Children.Clear();
        if (gridLines.IsChecked != true) return;
        double step = 20 * scale;
        while (step < 10) step *= 5;
        var ink = new SolidColorBrush(Windows.UI.Color.FromArgb(255, 232, 238, 245));
        for (double x = (view.TranslateX % step + step) % step; x < paper.ActualWidth; x += step)
            gridLayer.Children.Add(new Line { X1 = x, X2 = x, Y2 = paper.ActualHeight, Stroke = ink, StrokeThickness = 1 });
        for (double y = (view.TranslateY % step + step) % step; y < paper.ActualHeight; y += step)
            gridLayer.Children.Add(new Line { Y1 = y, Y2 = y, X2 = paper.ActualWidth, Stroke = ink, StrokeThickness = 1 });
    }

    private (double, double) Translation(Point p)
    {
        double dx = p.X - start.X, dy = p.Y - start.Y;
        if (dx * dx + dy * dy < 4) return (0, 0);
        dx /= scale;
        dy /= scale;
        if (snap.IsChecked != true || drawing == null) return (dx, dy);
        var anchor = gesture == "resize" ? Selection : drawing.Figures.FirstOrDefault(f => f.Id == anchorId);
        if (anchor == null || !drawing.Nodes.Any(n => n.Id == anchor.Id)) return (dx, dy);
        double x = anchor.Rect[0] + (gesture == "resize" ? anchor.Rect[2] : 0);
        double y = anchor.Rect[1] + (gesture == "resize" ? anchor.Rect[3] : 0);
        return (Snap(x + dx) - x, Snap(y + dy) - y);
    }

    private void ShowGesture(Point end)
    {
        Point first = ToWorld(start);
        if (gesture == "marquee" && drawing != null && marqueeBase != null)
        {
            chosen.Clear();
            chosen.UnionWith(marqueeBase);
            foreach (var f in drawing.Figures)
                if (!connectorIds.Contains(f.Id) && f.Rect[0] >= Math.Min(first.X, end.X) && f.Rect[1] >= Math.Min(first.Y, end.Y)
                    && f.Rect[0] + f.Rect[2] <= Math.Max(first.X, end.X) && f.Rect[1] + f.Rect[3] <= Math.Max(first.Y, end.Y))
                    chosen.Add(f.Id);
        }
        Mark();
        var accent = new SolidColorBrush(Colors.DodgerBlue);
        if (connectFrom != 0 && Selection is { Rect: var r })
        {
            overlay.Children.Add(new Line
            {
                X1 = r[0] + r[2] / 2, Y1 = r[1] + r[3] / 2, X2 = end.X, Y2 = end.Y,
                Stroke = accent, StrokeThickness = 2 / scale, StrokeDashArray = new DoubleCollection { 4, 3 }
            });
            return;
        }
        Place(overlay, new Rectangle
        {
            Fill = new SolidColorBrush(Windows.UI.Color.FromArgb(32, 30, 125, 235)),
            Stroke = accent, StrokeThickness = 1.5 / scale
        }, [Math.Min(first.X, end.X), Math.Min(first.Y, end.Y), Math.Abs(first.X - end.X), Math.Abs(first.Y - end.Y)]);
    }
}
