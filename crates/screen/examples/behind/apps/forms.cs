// A window made with Windows Forms, to be acted in from behind.
using System;
using System.Drawing;
using System.Windows.Forms;

class Surface : Control
{
    protected override void OnPaint(PaintEventArgs e) { e.Graphics.Clear(Color.FromArgb(0xf0, 0x90, 0x30)); }
    protected override void OnMouseDown(MouseEventArgs e) { Book.Note("paper " + (e.Button == MouseButtons.Right ? "right" : "down " + e.X + "," + e.Y)); }
    protected override void OnMouseUp(MouseEventArgs e) { if (e.Button == MouseButtons.Left) Book.Note("paper up " + e.X + "," + e.Y); }
    protected override void OnMouseWheel(MouseEventArgs e) { Book.Note("paper wheel " + e.Delta); }
}

class Window : Form
{
    T Put<T>(T control, string name, int x, int y, int width, int height) where T : Control
    {
        control.SetBounds(x, y, width, height);
        control.AccessibleName = name;
        Controls.Add(control);
        return control;
    }

    Window()
    {
        Text = "Trial forms";
        StartPosition = FormStartPosition.Manual;
        SetBounds(40, 40, 760, 620);
        KeyPreview = true;
        var menu = new MenuStrip();
        var file = new ToolStripMenuItem("File");
        file.DropDownItems.Add("Export", null, delegate { Book.Note("export"); });
        file.DropDownItems.Add("Grid", null, delegate { Book.Note("grid"); });
        file.DropDownOpened += delegate { Book.Note("menu open"); };
        menu.Items.Add(file);
        Controls.Add(menu);
        MainMenuStrip = menu;
        var save = Put(new Button { Text = "Save" }, "Save", 20, 40, 120, 32);
        save.Click += delegate { Book.Note("save"); };
        AcceptButton = save;
        var ask = Put(new Button { Text = "Ask" }, "Ask", 160, 40, 120, 32);
        ask.Click += delegate
        {
            using (var dialog = new Form { Text = "Keep the changes?", StartPosition = FormStartPosition.Manual, Left = 260, Top = 260, Width = 360, Height = 160 })
            {
                var keep = new Button { Text = "Keep", Left = 20, Top = 60, Width = 120, Height = 32 };
                keep.Click += delegate { Book.Note("keep"); dialog.Close(); };
                dialog.Controls.Add(keep);
                dialog.Shown += delegate { Book.Note("dialog open"); };
                dialog.Activated += delegate { Book.Note("dialog activated"); };
                dialog.ShowDialog(this);
            }
        };
        Put(new Button { Text = "Off", Enabled = false }, "Off", 300, 40, 120, 32);
        var corners = Put(new CheckBox { Text = "Round corners" }, "Round corners", 20, 84, 200, 28);
        corners.CheckedChanged += delegate { Book.Note(corners.Checked ? "corners on" : "corners off"); };
        var red = Put(new RadioButton { Text = "Red" }, "Red", 240, 84, 100, 28);
        red.CheckedChanged += delegate { if (red.Checked) Book.Note("colour red"); };
        var blue = Put(new RadioButton { Text = "Blue" }, "Blue", 350, 84, 100, 28);
        blue.CheckedChanged += delegate { if (blue.Checked) Book.Note("colour blue"); };
        var name = Put(new TextBox(), "Name", 110, 124, 300, 28);
        name.TextChanged += delegate { Book.Note("name=" + name.Text); };
        var notes = Put(new TextBox { Multiline = true, AcceptsReturn = true, ScrollBars = ScrollBars.Vertical }, "Notes", 110, 160, 300, 90);
        notes.TextChanged += delegate { Book.Note("notes=" + notes.Text); };
        var size = Put(new ComboBox { DropDownStyle = ComboBoxStyle.DropDownList }, "Size", 110, 262, 200, 28);
        size.Items.AddRange(new object[] { "Small", "Medium", "Large" });
        size.SelectedIndex = 0;
        size.SelectedIndexChanged += delegate { Book.Note("size=" + size.Text); };
        var lines = Put(new ListBox(), "Lines", 20, 310, 390, 200);
        for (int one = 1; one <= 200; one++) lines.Items.Add("Line " + one);
        lines.SelectedIndexChanged += delegate { Book.Note("line=" + (lines.SelectedIndex + 1)); };
        Put(new Surface(), "Paper", 440, 120, 280, 390);
        Activated += delegate { Book.Note("activated"); };
        Deactivate += delegate { Book.Note("deactivated"); };
        Shown += delegate { Book.Note("ready"); };
    }

    protected override bool ProcessCmdKey(ref Message message, Keys keys)
    {
        if (keys == (Keys.Control | Keys.S)) { Book.Note("shortcut save"); return true; }
        if (keys == Keys.F5) { Book.Note("grid"); return true; }
        return base.ProcessCmdKey(ref message, keys);
    }

    [STAThread]
    static void Main(string[] arguments)
    {
        Book.Begin(arguments[0]);
        Application.EnableVisualStyles();
        Application.Run(new Window());
    }
}
