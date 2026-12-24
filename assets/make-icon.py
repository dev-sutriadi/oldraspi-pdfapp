"""Ikon Ruztpi PDF, memakai gaya yang sama dengan oldraspi-desktop/assets/icons/make.py.
Butuh cairosvg dan Pillow: python3 make-icon.py
"""
import os
INK='#3a1020';R='#b8143c';RL='#ec5a80';RD='#7b0a2c';G='#3f8f3a';GL='#8ccb52';GD='#1f5a2a';C='#fff3dc';CD='#e0c8a8';W='#ffffff';P='#5a2038'
def r(x,y,w,h,f,rx=0,s=None,sw=2): return f'<rect x="{x}" y="{y}" width="{w}" height="{h}" rx="{rx}" fill="{f}"'+(f' stroke="{s}" stroke-width="{sw}"' if s else '')+'/>'
def p(d,f,s=None,sw=2,x=''): return f'<path d="{d}" fill="{f}"'+(f' stroke="{s}" stroke-width="{sw}" stroke-linejoin="round" stroke-linecap="round"' if s else '')+f' {x}/>'
def c(x,y,q,f): return f'<circle cx="{x}" cy="{y}" r="{q}" fill="{f}"/>'
def box(x,y,w,h,f,rx=2): return r(x,y,w,h,INK,rx+1)+r(x+2,y+2,w-4,h-4,f,max(rx-1,0))
ROWS=[(0,[-5.4,0,5.4]),(4.4,[-8,-2.7,2.7,8]),(9,[-6.4,0,6.4]),(13.2,[-3.4,3.4]),(16,[0])]
def berry(cx,cy,s=1,rot=0,hi=True):
    cc=[(x,y) for y,xs in ROWS for x in xs]
    o=''.join(c(x,y,3.6+2/s,INK) for x,y in cc)
    o+=''.join(c(x,y,3.7,RD) for x,y in cc)+p('M-6 1L6 1L8 5L0 17L-8 5Z',RD)
    o+=''.join(c(x-.3,y-.4,2.75,R) for x,y in cc)
    if hi:o+=''.join(c(x-.9,y-1.1,1.1,RL) for x,y in cc)
    return f'<g transform="translate({cx} {cy}) rotate({rot}) scale({s})">{o}</g>'
def leaf(cx,cy,s=1,rot=0):
    # satu daun, pangkal di 0,0, mengarah ke kanan atas
    return f'<g transform="translate({cx} {cy}) rotate({rot}) scale({s})">'+p('M0 0C1 -7 7 -9 14 -8C13 -1 8 3 0 0Z',G,INK,2/s)+p('M2 -1.4C5 -5 8 -6 12 -7C8 -7.6 3 -6 2 -1.4Z',GL)+'</g>'
def mini(cx,cy,q=4.2):  # beri kecil dari butiran, terbaca pada 16 px
    k=q/4.2;pts=[(-2.6,-1.6),(0,-2.2),(2.6,-1.6),(-2.6,1.6),(0,1),(2.6,1.6),(-1.3,4.2),(1.3,4.2)]
    o=''.join(c(cx+x*k,cy+y*k,2.5*k,RD) for x,y in pts)+''.join(c(cx+x*k,cy+y*k,1.45*k,R) for x,y in pts)+''.join(c(cx+x*k-.4*k,cy+y*k-.4*k,.65*k,RL) for x,y in pts)
    return o+p(f'M{cx} {cy-3.6*k}C{cx+.5*k} {cy-6.6*k} {cx+3*k} {cy-7*k} {cx+5*k} {cy-6.8*k}C{cx+4.6*k} {cy-4.4*k} {cx+2.4*k} {cy-3.2*k} {cx} {cy-3.6*k}Z',G)
# Huruf "PDF", 5x5 titik per huruf.
PDF_DOTS=[(x0+i,16.5+j) for x0,rows in ((5,('####.','#...#','####.','#....','#....')),(11.5,('####.','#...#','#...#','#...#','####.')),(18,('####','#...','###.','#...','#...'))) for j,row in enumerate(rows) for i,ch in enumerate(row) if ch=='#']
I={}
# Kertas dengan sudut terlipat, baris teks, pita merah, dan buah beri kecil.
I['pdf']=p('M5 2H20L27 9V30H5Z',INK)+p('M7 4H19V10H25V28H7Z',W)+p('M20 5L24 9H20Z',CD)+r(10,7,7,2,CD)+r(10,11,7,2,CD)+r(2,14,23,10,INK,2)+r(3,15,21,8,R,1)+r(3,15,21,2,RL,1)+''.join(r(x,y,1,1,W) for x,y in PDF_DOTS)+mini(22,24.5,3.6)

def render():
    import io, cairosvg
    from PIL import Image
    here = os.path.dirname(os.path.abspath(__file__))
    for name, body in I.items():
        svg = f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 32 32" width="32" height="32">{body}</svg>\n'
        open(f"{here}/{name}.svg", "w").write(svg)
        for n in (16, 32, 48):
            png = cairosvg.svg2png(bytestring=svg.encode(), output_width=n, output_height=n)
            open(f"{here}/ruztpi-{name}-{n}.png", "wb").write(png)
            if n < 48:
                rgba = Image.open(io.BytesIO(png)).convert("RGBA").tobytes()
                argb = bytearray(rgba)
                argb[0::4], argb[2::4] = rgba[2::4], rgba[0::4]
                open(f"{here}/icon-{n}.argb", "wb").write(argb)


if __name__ == "__main__":
    render()
