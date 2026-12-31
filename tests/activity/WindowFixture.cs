using System;
using System.Drawing;
using System.Net;
using System.Net.Sockets;
using System.Text;
using System.Windows.Forms;

class ActivitySample {
    static void ServePage(TcpListener listener) {
        var body = Encoding.UTF8.GetBytes(
            "<!doctype html><meta charset=utf-8><title>Qingye Activity Fixture</title>" +
            "<style>body{font:20px system-ui;padding:8vw;background:#eaf9f6;color:#16534d}</style>" +
            "<h1>青野足迹 · 本机验收页</h1><p>此页只提供静态示例。验收后可以关闭。</p>");
        var header = Encoding.ASCII.GetBytes(
            "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\n" +
            "Cache-Control: no-store\r\nConnection: close\r\nContent-Length: " + body.Length + "\r\n\r\n");
        try {
            while (true) {
                using (var client = listener.AcceptTcpClient())
                using (var stream = client.GetStream()) {
                    stream.ReadTimeout = stream.WriteTimeout = 1500;
                    try {
                        if (stream.Read(new byte[4096], 0, 4096) == 0) continue;
                        stream.Write(header, 0, header.Length);
                        stream.Write(body, 0, body.Length);
                    } catch (System.IO.IOException) {
                        // 浏览器可能提前断开预连接。
                    }
                }
            }
        } catch (ObjectDisposedException) {
        } catch (SocketException) {
        }
    }

    [STAThread]
    static void Main() {
        Application.EnableVisualStyles();
        var view = new Form {
            Text = "Activity sample",
            StartPosition = FormStartPosition.CenterScreen,
            ClientSize = new Size(820, 530),
            BackColor = Color.FromArgb(20, 60, 70)
        };
        var list = new ListBox { Size = new Size(280, 44), Location = new Point(30, 8), IntegralHeight = false };
        list.Items.AddRange(new string[] {"Monthly report", "Garden planning"});
        list.SelectedIndex = 0;
        var badge = new Label {
            Text = "Monthly report review",
            AutoSize = true,
            Location = new Point(105, 170),
            Font = new Font("Segoe UI", 31),
            ForeColor = Color.White
        };
        var subtitle = new Label {
            Text = "月度报告与成果回顾",
            AutoSize = true,
            Location = new Point(105, 245),
            Font = new Font("Microsoft YaHei", 25),
            ForeColor = Color.White
        };
        var web = new LinkLabel {
            Text = "网页",
            AccessibleName = "打开本机验收页",
            AutoSize = true,
            Location = new Point(742, 18),
            Font = new Font("Microsoft YaHei", 13),
            LinkColor = Color.White,
            TabIndex = 1
        };
        TcpListener listener = null;
        web.LinkClicked += (sender, args) => {
            if (listener == null) {
                listener = new TcpListener(IPAddress.Loopback, 0);
                listener.Start();
                System.Threading.ThreadPool.QueueUserWorkItem(_ => ServePage(listener));
            }
            var port = ((IPEndPoint)listener.LocalEndpoint).Port;
            var url = "http://127.0.0.1:" + port + "/fixture/readme?demo=temporary#sample";
            System.Diagnostics.Process.Start(new System.Diagnostics.ProcessStartInfo(url) { UseShellExecute = true });
        };
        view.FormClosed += (sender, args) => { if (listener != null) listener.Stop(); };
        view.Controls.AddRange(new Control[] {list, badge, subtitle, web});
        var timer = new Timer { Interval = 6500 };
        timer.Tick += (sender, args) => {
            timer.Stop();
            view.BackColor = Color.AliceBlue;
            web.LinkColor = Color.DarkSlateGray;
            list.SelectedIndex = 1;
            badge.ForeColor = Color.Black;
            badge.Text = "Garden planning";
            subtitle.ForeColor = Color.Black;
            subtitle.Text = "植物园路线规划";
        };
        view.Shown += (sender, args) => { list.Focus(); timer.Start(); };
        Application.Run(view);
    }
}
