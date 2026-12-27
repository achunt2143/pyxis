use IO::Socket::UNIX; my @s; for (1..100) { push @s, IO::Socket::UNIX->new(Peer => "/run/user/1000/pyxis/echo.sock") or die "no $!"; } print "CONNECTED ".scalar(@s)."\n"; $|=1; sleep 60;
