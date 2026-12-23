// A window made with WPF, to be acted in from behind.
using System;
using System.Windows;
using System.Windows.Automation;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Media;

class Surface : FrameworkElement
{
    protected override void OnRender(DrawingContext context) { context.DrawRectangle(new SolidColorBrush(Color.FromRgb(0xf0, 0x90, 0x30)), null, new Rect(RenderSize)); }
    string At(MouseEventArgs e) { var at = e.GetPosition(this); return Math.Round(at.X) + "," + Math.Round(at.Y); }
    protected override void OnMouseLeftButtonDown(MouseButtonEventArgs e) { Book.Note("paper down " + At(e)); }
    protected override void OnMouseLeftButtonUp(MouseButtonEventArgs e) { Book.Note("paper up " + At(e)); }
    protected override void OnMouseRightButtonUp(MouseButtonEventArgs e) { Book.Note("paper right"); }
    protected override void OnMouseWheel(MouseWheelEventArgs e) { Book.Note("paper wheel " + e.Delta); }
}

class Window1 : Window
{
    readonly Canvas canvas = new Canvas();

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

    Window1()
    {
        Title = "Trial wpf";
        WindowStartupLocation = WindowStartupLocation.Manual;
        Left = 40; Top = 40; Width = 760; Height = 620;
        Content = canvas;
        var menu = new Menu();
        var file = new MenuItem { Header = "File" };
        var export = new MenuItem { Header = "Export" };
        export.Click += delegate { Book.Note("export"); };
        var grid = new MenuItem { Header = "Grid" };
        grid.Click += delegate { Book.Note("grid"); };
        file.Items.Add(export);
        file.Items.Add(grid);
        file.SubmenuOpened += delegate { Book.Note("menu open"); };
        menu.Items.Add(file);
        Put(menu, "Menu", 0, 0, 740, 24);
        var save = Put(new Button { Content = "Save", IsDefault = true }, "Save", 20, 40, 120, 32);
        save.Click += delegate { Book.Note("save"); };
        var ask = Put(new Button { Content = "Ask" }, "Ask", 160, 40, 120, 32);
        ask.Click += delegate
        {
            var keep = new Button { Content = "Keep", Width = 120, Height = 32 };
            var dialog = new Window { Title = "Keep the changes?", Owner = this, Left = 260, Top = 260, Width = 360, Height = 160, Content = keep };
            keep.Click += delegate { Book.Note("keep"); dialog.Close(); };
            dialog.ContentRendered += delegate { Book.Note("dialog open"); };
            dialog.Activated += delegate { Book.Note("dialog activated"); };
            dialog.ShowDialog();
        };
        Put(new Button { Content = "Off", IsEnabled = false }, "Off", 300, 40, 120, 32);
        var corners = Put(new CheckBox { Content = "Round corners" }, "Round corners", 20, 88, 200, 24);
        corners.Checked += delegate { Book.Note("corners on"); };
        corners.Unchecked += delegate { Book.Note("corners off"); };
        var red = Put(new RadioButton { Content = "Red" }, "Red", 240, 88, 100, 24);
        red.Checked += delegate { Book.Note("colour red"); };
        var blue = Put(new RadioButton { Content = "Blue" }, "Blue", 350, 88, 100, 24);
        blue.Checked += delegate { Book.Note("colour blue"); };
        var name = Put(new TextBox(), "Name", 110, 124, 300, 28);
        name.TextChanged += delegate { Book.Note("name=" + name.Text); };
        var notes = Put(new TextBox { AcceptsReturn = true }, "Notes", 110, 160, 300, 90);
        notes.TextChanged += delegate { Book.Note("notes=" + notes.Text); };
        var size = Put(new ComboBox(), "Size", 110, 262, 200, 28);
        foreach (var one in new[] { "Small", "Medium", "Large" }) size.Items.Add(one);
        size.SelectedIndex = 0;
        size.SelectionChanged += delegate { Book.Note("size=" + size.SelectedItem); };
        var lines = Put(new ListBox(), "Lines", 20, 310, 390, 200);
        for (int one = 1; one <= 200; one++) lines.Items.Add("Line " + one);
        lines.SelectionChanged += delegate { Book.Note("line=" + (lines.SelectedIndex + 1)); };
        Put(new Surface(), "Paper", 440, 120, 280, 390);
        PreviewKeyDown += delegate(object sender, KeyEventArgs e)
        {
            if (e.Key == Key.S && Keyboard.Modifiers == ModifierKeys.Control) { Book.Note("shortcut save"); e.Handled = true; }
            if (e.Key == Key.F5) { Book.Note("grid"); e.Handled = true; }
        };
        Activated += delegate { Book.Note("activated"); };
        Deactivated += delegate { Book.Note("deactivated"); };
        ContentRendered += delegate { Book.Note("ready"); };
    }

    [STAThread]
    static void Main(string[] arguments)
    {
        Book.Begin(arguments[0]);
        // Drawn without the graphics card, to know what a white picture is due to.
        if (arguments.Length > 1 && arguments[1] == "soft") RenderOptions.ProcessRenderMode = System.Windows.Interop.RenderMode.SoftwareOnly;
        new Application().Run(new Window1());
    }
}
