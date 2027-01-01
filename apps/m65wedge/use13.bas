10 trap 30
20 chdir "..",u12:goto 20
30 trap:chdir "mega65",u12:chdir "bin",u12
40 set def 13
50 run "m65wedge.prg",u12
