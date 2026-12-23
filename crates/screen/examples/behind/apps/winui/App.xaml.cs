// A window made with WinUI 3, as the newest applications of Windows are, to
// be acted in from behind.
using Microsoft.UI;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using System;
using Windows.Graphics;
using Windows.System;

namespace Trial;

public partial class App : Application
{
    Window window;
    readonly Canvas canvas = new();

    public App()
    {
        InitializeComponent();
        UnhandledException += (_, e) => Book.Note("broke: " + e.Message);
    }

    T Put<T>(T control, string name, double x, double y, double width, double height) where T : FrameworkElement
    {
        Canvas.SetLeft(control, x);
        Canvas.SetTop(control, y);
        control.Width = width;
        control.Height = height;
        AutomationProperties.SetName(control, name);
        canvas.Children.Add(control);
        return control;
    }

    protected override void OnLaunched(LaunchActivatedEventArgs _)
    {
        Book.Begin(Environment.GetCommandLineArgs()[1]);
        window = new Window { Title = "Trial winui", Content = canvas };
        window.AppWindow.MoveAndResize(new RectInt32(40, 40, 800, 700));
        var export = new MenuFlyoutItem { Text = "Export" };
        export.Click += (_, _) => Book.Note("export");
        var grid = new MenuFlyoutItem { Text = "Grid" };
        grid.Click += (_, _) => Book.Note("grid");
        var file = new MenuBarItem { Title = "File", Items = { export, grid } };
        Put(new MenuBar { Items = { file } }, "Menu", 0, 0, 300, 40);
        var save = Put(new Button { Content = "Save" }, "Save", 20, 44, 120, 32);
        save.Click += (_, _) => Book.Note("save");
        var ask = Put(new Button { Content = "Ask" }, "Ask", 160, 44, 120, 32);
        ask.Click += async (_, _) =>
        {
            var dialog = new ContentDialog { Title = "Keep the changes?", PrimaryButtonText = "Keep", XamlRoot = canvas.XamlRoot };
            dialog.Opened += (_, _) => Book.Note("dialog open");
            if (await dialog.ShowAsync() == ContentDialogResult.Primary) Book.Note("keep");
        };
        Put(new Button { Content = "Off", IsEnabled = false }, "Off", 300, 44, 120, 32);
        var corners = Put(new CheckBox { Content = "Round corners" }, "Round corners", 20, 84, 200, 32);
        corners.Checked += (_, _) => Book.Note("corners on");
        corners.Unchecked += (_, _) => Book.Note("corners off");
        var red = Put(new RadioButton { Content = "Red" }, "Red", 240, 84, 100, 32);
        red.Checked += (_, _) => Book.Note("colour red");
        var blue = Put(new RadioButton { Content = "Blue" }, "Blue", 350, 84, 100, 32);
        blue.Checked += (_, _) => Book.Note("colour blue");
        var name = Put(new TextBox(), "Name", 20, 124, 390, 32);
        name.TextChanged += (_, _) => Book.Note("name=" + name.Text);
        name.KeyDown += (_, e) => { if (e.Key == VirtualKey.Enter) Book.Note("save"); };
        var notes = Put(new TextBox { AcceptsReturn = true }, "Notes", 20, 164, 390, 90);
        notes.TextChanged += (_, _) => Book.Note("notes=" + notes.Text);
        var size = Put(new ComboBox(), "Size", 20, 262, 200, 32);
        foreach (var one in new[] { "Small", "Medium", "Large" }) size.Items.Add(one);
        size.SelectedIndex = 0;
        size.SelectionChanged += (_, _) => Book.Note("size=" + size.SelectedItem);
        var lines = Put(new ListView(), "Lines", 20, 310, 390, 200);
        for (int one = 1; one <= 200; one++) lines.Items.Add("Line " + one);
        lines.SelectionChanged += (_, _) => Book.Note("line=" + (lines.SelectedIndex + 1));
        var paper = Put(new Grid { Background = new SolidColorBrush(ColorHelper.FromArgb(255, 0xf0, 0x90, 0x30)) }, "Paper", 440, 120, 280, 390);
        string At(PointerRoutedEventArgs e) { var at = e.GetCurrentPoint(paper).Position; return Math.Round(at.X) + "," + Math.Round(at.Y); }
        paper.PointerPressed += (_, e) => Book.Note("paper down " + At(e));
        paper.PointerReleased += (_, e) => Book.Note("paper up " + At(e));
        paper.RightTapped += (_, _) => Book.Note("paper right");
        paper.PointerWheelChanged += (_, e) => Book.Note("paper wheel " + e.GetCurrentPoint(paper).Properties.MouseWheelDelta);
        var keep = new KeyboardAccelerator { Key = VirtualKey.S, Modifiers = VirtualKeyModifiers.Control };
        keep.Invoked += (_, e) => { Book.Note("shortcut save"); e.Handled = true; };
        var refresh = new KeyboardAccelerator { Key = VirtualKey.F5 };
        refresh.Invoked += (_, e) => { Book.Note("grid"); e.Handled = true; };
        canvas.KeyboardAccelerators.Add(keep);
        canvas.KeyboardAccelerators.Add(refresh);
        window.Activated += (_, e) => Book.Note(e.WindowActivationState == WindowActivationState.Deactivated ? "deactivated" : "activated");
        canvas.Loaded += (_, _) => Book.Note("ready");
        window.Activate();
    }
}
