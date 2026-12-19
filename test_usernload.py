import struct
import socket
import unittest
from usernload import address, snapshot, rates, spark, speed

DEV = {"wan": {"192.0.2.2"}, "lan": {"10.0.0.1"}, "lo": {"127.0.0.1"}}


def line(sk="a", src="192.0.2.2", dst="203.0.113.1", rx=100, tx=20):
    return (f"0 0 {src}:5000 {dst}:443 uid:123 ino:44 sk:{sk} "
            f"bytes_sent:{tx} bytes_received:{rx}")


class NetworkTests(unittest.TestCase):
    def test_diag_counters_and_mapped_ipv6(self):
        from usernload import diag_connection
        msg = bytearray(72 + 8 + 212)
        struct.pack_into("=B", msg, 0, socket.AF_INET6)
        struct.pack_into("!HH", msg, 4, 5000, 443)
        msg[8:24] = socket.inet_pton(socket.AF_INET6, "::ffff:192.0.2.2")
        msg[24:40] = socket.inet_pton(socket.AF_INET6, "::1")
        struct.pack_into("=III", msg, 40, 0, 10, 1)
        struct.pack_into("=I", msg, 64, 123)
        struct.pack_into("=HH", msg, 72, 5, 8)
        struct.pack_into("=HH", msg, 80, 212, 2)
        struct.pack_into("=QQ", msg, 84+120, 20, 2**36)
        struct.pack_into("=Q", msg, 84+200, 30)
        key = (123, "10000000a", "[::ffff:192.0.2.2]:5000", "[::1]:443")
        self.assertEqual(diag_connection(msg), (key, (2**36, 30), "192.0.2.2", "::1", True, None))
        struct.pack_into("=H", msg, 80, 140)
        self.assertEqual(diag_connection(msg[:220])[1], (2**36, 20))
        with self.assertRaises(ValueError):
            diag_connection(msg[:219])

    def test_interrupted_dump(self):
        from usernload import diag_dump
        from unittest.mock import Mock
        sock = Mock()
        sock.recvmsg.return_value = (struct.pack("=IHHII",16,3,0x10,1,0), [], 0, (0,0))
        with self.assertRaises(ValueError):
            list(diag_dump(sock, socket.AF_INET))

    def test_users(self):
        old = snapshot(line(), DEV)
        new = snapshot(line(rx=500, tx=200)+"\n"+line("b"), DEV)
        self.assertEqual(rates(old, new, 2), {123:[250,100,2]})
        self.assertEqual(rates(new, old, 1), {123:[0,0,1]})

    def test_local(self):
        for dst in ["127.0.0.2","[::1]","[::ffff:127.0.0.1]","10.0.0.1"]:
            self.assertFalse(snapshot(line(dst=dst), DEV))
            self.assertTrue(snapshot(line(dst=dst), DEV, include_local=True))

    def test_interface(self):
        self.assertFalse(snapshot(line(), DEV, "lan"))
        self.assertTrue(snapshot(line(src="[::ffff:192.0.2.2]"), DEV, "wan"))
        self.assertEqual(address("[fe80::1%eth0]"),"fe80::1")

    def test_root(self):
        root = snapshot(line().replace("uid:123 ",""), DEV)
        self.assertEqual(rates({},root,1),{0:[100,20,1]})

    def test_bit_rates(self):
        for value, label in [(0,"0.00 bps"), (125,"1.00 kbps"),
                             (12500000,"100.00 Mbps"), (125000000,"1.00 Gbps"),
                             (125000000000,"1.00 Tbps")]:
            self.assertEqual(speed(value, bits=True), label)
        self.assertEqual(speed(12500000), "12.50 MB/s")

    def test_history(self):
        self.assertEqual(spark([100,0,1,2],3),"·▄█")
        self.assertEqual(spark([0,0],3,True)," ..")
        self.assertEqual(speed(1250000),"1.25 MB/s")



from types import SimpleNamespace
from unittest.mock import patch
from usernload import View, Monitor, Cursor


class DisplayTests(unittest.TestCase):
    def setUp(self):
        self.a = SimpleNamespace(interface=None,include_local=False,uid_min=1000,
            sort="user",order="asc",smooth=3,scale="shared",ascii=False,history=4,hold=15,rx_max=0,tx_max=0)
        self.v = View(self.a)

    def test_filter(self):
        self.v.rows = {0:[0,0,1],1001:[0,1,1],1002:[0,0,3]}
        c = Cursor()
        with patch("usernload.username", side_effect={0:"root",1001:"Alice",1002:"alix"}.get):
            c.editing = True
            for k in "ALq":
                c.edit(ord(k))
            self.assertEqual(c.groups(self.v), ([], []))
            c.edit(127)
            c.edit(10)
            self.assertFalse(c.editing)
            self.assertEqual(c.groups(self.v), ([], [1001,1002]))
            c.active_only = True
            self.assertEqual(c.groups(self.v), ([], [1001]))
            c.uid = 1002
            c.enter(c.groups(self.v))
            self.assertEqual(c.uid, 1001)
            c.active_only = False
            c.query = "1002"
            self.assertEqual(c.groups(self.v), ([], [1002]))
            c.edit(27)
            self.assertEqual(c.groups(self.v), self.v.groups())

    def test_help_fits_minimum_terminal(self):
        from usernload import draw_help, SHORTCUTS
        lines = [list(" " * 64) for _ in range(11)]

        def put(y, x, text, *style):
            self.assertTrue(0 <= y < 11)
            self.assertTrue(0 <= x and x + len(text) <= 63)
            lines[y][x:x+len(text)] = text

        draw_help(put, 11, 64)
        for i, fields in enumerate(SHORTCUTS, 1):
            for field in fields:
                self.assertIn(field, "".join(lines[i]))

    def test_help_brand(self):
        from usernload import draw_help
        for height in (11, 16, 17, 24):
            for ascii_only in (False, True):
                lines = [list(" " * 64) for _ in range(height)]

                def put(y, x, text, *style):
                    self.assertTrue(0 <= y < height and 0 <= x <= 63-len(text))
                    lines[y][x:x+len(text)] = text

                draw_help(put, height, 64, ascii_only)
                screen = "\n".join(map("".join, lines))
                self.assertIn("Keyboard shortcuts", screen)
                if height < 17:
                    self.assertIn("usernload", screen)
                else:
                    logo = screen.split("Keyboard shortcuts")[0]
                    self.assertIn("#" if ascii_only else "█", logo)
                    self.assertEqual(screen.isascii(), ascii_only)

    def test_sampling_windows(self):
        coarse = View(self.a)
        for view in (coarse,self.v):
            view.update(0,{(123,):(100,20)},(500,200))
        self.v.update(.25,{(123,):(200,20)},(700,200))
        for view in (coarse,self.v):
            view.update(1,{(123,):(200,50)},(700,240))
            self.assertEqual(view.stats[123].total,[100,30])
            self.assertEqual(view.stats[None].total,[100,30])
            self.assertEqual(view.nic_stats.total,[200,40])
        self.assertEqual(coarse.stats[123].high,[100,30])
        self.assertEqual(self.v.stats[123].high,[400,40])
        self.assertEqual(self.v.stats[123].low,[0,0])
        self.assertEqual(self.v.nic_stats.high[0],800)

    def test_closed_socket_and_resume(self):
        self.v.update(0,{},(0,0))
        self.v.update(1,{},(500,200))
        self.assertEqual(self.v.stats[None].total,[0,0])
        self.assertEqual(self.v.nic_stats.total,[500,200])
        self.v.previous = None
        self.v.update(5,{},(900,300))
        self.v.update(6,{(123,):(10,5)},(910,305))
        self.assertEqual(self.v.nic_stats.total,[510,205])
        self.v.update(25,{},(910,305))
        self.v.reset_scale()
        self.v.update(26,{(123,):(20,10)},(930,315))
        self.assertEqual(self.v.stats[123].total,[30,15])

    def test_group_and_sort(self):
        self.v.rows = {0:[200,1,1],9:[100,2,2],1001:[50,100,4],1002:[10,300,4]}
        with patch("usernload.username",side_effect={0:"root",9:"daemon",1001:"zoe",1002:"amy"}.get):
            self.assertEqual(self.v.groups(),([9,0],[1002,1001]))
            self.a.order="desc"
            self.assertEqual(self.v.groups(),([0,9],[1001,1002]))
            self.a.order="asc"
            self.a.sort="up"
            self.assertEqual(self.v.groups(),([0,9],[1001,1002]))
            self.a.order="desc"
            self.assertEqual(self.v.groups(),([9,0],[1002,1001]))
            self.a.sort="down"
            self.assertEqual(self.v.groups(),([0,9],[1001,1002]))

    def test_idle_and_peak(self):
        self.v.update(0,{},(0,0))
        self.v.update(1,{(10,): (800,9)},(800,9))
        self.v.update(2,{},(800,9))
        self.assertEqual(self.v.rows[10],[0,0,0])
        self.assertEqual(self.v.history[10][-1], [0,0])
        self.v.update(14,{},(800,9))
        self.assertEqual(self.v.scales[10][0],1000)
        self.v.update(17,{},(800,9))
        self.assertNotIn(10,self.v.rows)
        self.assertNotIn(10,self.v.history)

    def test_select_and_return(self):
        c = Cursor()
        groups = ([0],[1010,1020])
        c.move(groups,1)
        self.assertEqual(c.uid,0)
        c.move(groups,1)
        c.enter(([0],[1020,1010]))
        self.assertTrue(c.detail)
        c.move(groups,1)
        self.assertEqual((c.uid,c.scroll),(1010,1))
        c.enter(groups)
        self.assertEqual((c.uid,c.detail,c.scroll),(1010,False,0))
        c.tab(groups)
        self.assertEqual(c.uid,0)

    def test_empty_or_changed_view(self):
        c = Cursor()
        c.enter(([],[]))
        self.assertFalse(c.detail)
        c.enter(([],[1001]))
        c.move(([],[]),1)
        self.assertEqual(c.uid,1001)

    def test_socket_details(self):
        procs = {}
        data = line() + ' users:(("python",pid=345,fd=9))'
        sample = snapshot(data,DEV,processes=procs)
        key = next(iter(sample))
        self.assertEqual(procs[key],"345 python")
        links = {}
        result = rates({},sample,2,links)
        self.assertEqual(tuple(result[123][:2]),links[key])

    def test_scale_modes(self):
        self.v.update(0,{},(0,0))
        self.v.update(1,{(1,):(1000,10),(2,):(10,100)},(1010,110))
        self.assertEqual(self.v.shared["system"],[1000,100])
        self.assertEqual(self.v.graph(2,0,1),"▁")
        self.assertEqual(self.v.graph(2,1,1),"█")
        self.a.scale="auto"
        self.assertEqual(self.v.graph(2,0,1),"█")
        self.a.scale="log"
        self.assertEqual(self.v.graph(2,0,1),"▃")
        self.assertEqual(self.v.graph(1,0,1),"█")

    def test_separate_group_scales(self):
        self.v.update(0,{},(0,0))
        self.v.update(1,{(0,):(10**9,10), (1001,):(100,10**8),
                         (1002,):(10,0)},(0,0))
        for mode in ("shared", "log"):
            self.a.scale = mode
            for _ in range(2):
                self.assertEqual(self.v.shared["system"],[10**9,10])
                self.assertEqual(self.v.shared["users"],[100,10**8])
                self.assertEqual(self.v.graph(1001,0,1),"█")
                self.assertEqual(self.v.graph(0,1,1),"█")
                self.assertNotEqual(self.v.graph(1002,0,1),"█")
                self.assertEqual(self.v.scales[None],[2*10**9,2*10**8])
                self.v.reset_scale()
        self.a.scale = "auto"
        self.assertEqual(self.v.graph(1002,0,1),"█")

    def test_system_classifier(self):
        self.a.uid_min=2000
        with patch("usernload.username",side_effect=lambda x: "nobody" if x==65534 else "example"):
            self.assertEqual(self.v.group_for(1999),"system")
            self.assertEqual(self.v.group_for(2000),"users")
            self.assertEqual(self.v.group_for(65534),"system")

    def test_zero_and_restart(self):
        self.v.update(0,{},(0,0))
        self.v.update(1,{(1,):(1000,100)},(0,0))
        self.v.update(2,{(1,):(1000,300)},(0,0))
        self.assertEqual(self.v.graph(1,0,2),"█·")
        self.assertTrue(100 < self.v.history[1][-1][1] < 200)
        self.v.update(4,{(1,):(1001,300)},(0,0))
        self.assertEqual(self.v.history[1][-1],[0.5,0])
        self.assertEqual(self.v.graph(1,0,3),"█·▁")
        self.assertEqual(self.v.graph(None,1,1),"·")

    def test_rescale_shared(self):
        self.a.rx_max=200
        self.v.update(0,{},(0,0))
        self.v.update(1,{(1,):(1000,1000)},(0,0))
        for i in range(2,6):
            self.v.update(i,{(1,):(1000,1000)},(0,0))
        self.assertEqual(self.v.shared["system"],[200,1000])
        self.v.reset_scale()
        self.assertEqual(self.v.shared["system"],[200,0])

    def test_fixed_scale(self):
        self.assertEqual(spark([25,50,200],3,False,100),"▂▄█")

    @patch("usernload.diag_connections", side_effect=PermissionError)
    def test_interface_refresh_and_local_filter(self, diag):
        data = "\n".join([line(), line("b", dst="[::ffff:127.0.0.2]"),
                          line("c", dst="10.0.0.1"), line("d", src="127.0.0.1", dst="[::1]")])
        changed = dict(DEV, lan=DEV["wan"], wan=set())
        with patch("usernload.interfaces", side_effect=[DEV, changed]), \
             patch("usernload.nic_totals", return_value=(0, 0)), \
             patch("usernload.command", return_value=data):
            m = Monitor(self.a)
            m.sample()
            for name in m.choices:
                self.assertEqual(m.views[name].previous[1], snapshot(data, DEV, name, name == "lo"))
            m.samples = 30
            m.sample()
            diag.assert_called_once()
            self.assertEqual(m.views["wan"].previous[1], {})
            self.assertEqual(m.views["lan"].previous[1], snapshot(data, changed, "lan"))

    @patch("usernload.diag_connections", side_effect=OSError)
    def test_switch(self, diag):
        with patch("usernload.interfaces",return_value=DEV), patch("usernload.nic_totals",return_value=(0,0)), patch("usernload.command",side_effect=[line(),line(rx=500)]), patch("usernload.time.monotonic",side_effect=[0.,1.]):
            m=Monitor(self.a)
            m.sample()
            m.sample()
            m.switch(1)
            self.assertEqual(m.active.total[0],400)
            m.switch(1)
            self.assertEqual(m.active.total[0],0)
            m.switch(-1)
            self.assertEqual(m.active.history[123][-1][0],400)
            m.switch(-2)
            self.assertEqual(self.a.interface,"lo")


if __name__ == "__main__":
    unittest.main()
