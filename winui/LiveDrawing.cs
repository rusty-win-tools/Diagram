using System.Text.Json;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Windows.Foundation;

namespace RustyPreview;

public sealed partial class MainWindow
{
    private StackPanel? penWidthPanel;
    private HashSet<int> connectorIds = [];
    private HashSet<int>? marqueeBase;
    private readonly Dictionary<int, Figure> liveFigures = [];
    private bool linkedMove, previewing;
    private object? nextPreview;
    private int previewGeneration;
    private Point previewOffset;

    private bool Movable() => chosen.Any(id => !connectorIds.Contains(id));

    private static object ResizeCommand(Figure f, double dx, double dy) => new
    {
        op = "resize", id = f.Id, width = Math.Clamp(f.Rect[2] + dx, 52, 3000),
        height = Math.Clamp(f.Rect[3] + dy, 32, 3000)
    };

    private static StackPanel WidthSlider(NumberBox width)
    {
        var slider = new Slider { Minimum = 1, Maximum = 32, Value = width.Value, StepFrequency = 0.5 };
        AutomationProperties.SetName(slider, "Pen width");
        slider.ValueChanged += (_, e) => width.Value = e.NewValue;
        width.ValueChanged += (_, e) => { if (double.IsFinite(e.NewValue)) slider.Value = e.NewValue; };
        return new StackPanel { Children = { width, slider } };
    }

    private static double Value(NumberBox field) => double.IsFinite(field.Value) ? field.Value :
        throw new InvalidOperationException($"Enter a value for {field.Header}.");

    private void EditFields(Func<object> command, params FrameworkElement[] fields)
    {
        var unchanged = hint.Text;
        void Edited()
        {
            if (busy || filling || pointer != null) return;
            if (!Unapplied)
            {
                RestoreFigures();
                hint.Text = unchanged;
                return;
            }
            hint.Text = "Previewing details. Press Ctrl+Enter to apply them as one edit, or choose Reset to cancel.";
            try { PreviewFigures(command()); }
            catch (InvalidOperationException error) { hint.Text = error.Message; }
        }
        foreach (var field in fields)
        {
            switch (field)
            {
                case TextBox text: text.TextChanged += (_, _) => Edited(); break;
                case NumberBox number: number.ValueChanged += (_, _) => Edited(); break;
                case ComboBox kind: kind.SelectionChanged += (_, _) => Edited(); break;
                case CheckBox toggle: toggle.Click += (_, _) => Edited(); break;
            }
        }
        applyFields = async () =>
        {
            if (pointer != null || busy) return;
            canvasFocus.Focus(FocusState.Programmatic);
            await Change(command(), replaceFields: true);
        };
        var apply = ActionButton("Apply changes", applyFields, true);
        ToolTipService.SetToolTip(apply, "Apply changes (Ctrl+Enter)");
        var actions = RustyUi.Toolbar(apply, Click("Reset", Details));
        actions.Margin = new(0, 8, 0, 0);
        editActions.Content = actions;
    }

    private void StopPreviewRequests()
    {
        previewGeneration++;
        nextPreview = null;
    }

    private void RestoreFigures()
    {
        StopPreviewRequests();
        if (liveFigures.Count == 0 || drawing == null) return;
        foreach (var f in drawing.Figures)
            if (liveFigures.ContainsKey(f.Id)) PaintFigure(layers[f.Id], f);
        liveFigures.Clear();
        Mark();
    }

    // One preview owns the engine pipe. Coalesce pointer motion and keystrokes;
    // releasing a gesture or switching objects invalidates its outstanding reply.
    private async void PreviewFigures(object change)
    {
        nextPreview = change;
        if (previewing) return;
        previewing = true;
        try
        {
            await GuardAsync(async () =>
            {
                while (nextPreview is object request && !hostClosing)
                {
                    nextPreview = null;
                    int generation = previewGeneration;
                    JsonElement response;
                    try { response = await CallAsync(new { op = "preview", change = request }); }
                    catch (PreviewException error) when (!error.Disconnected)
                    {
                        if (generation == previewGeneration) hint.Text = error.Message;
                        continue;
                    }
                    if (generation != previewGeneration || busy || hostClosing) continue;
                    foreach (var f in response.Deserialize<Figure[]>(drawingOptions) ?? [])
                    {
                        PaintFigure(layers[f.Id], f);
                        liveFigures[f.Id] = f;
                    }
                    Mark(previewOffset.X, previewOffset.Y);
                }
            });
        }
        finally { previewing = false; }
    }
}
