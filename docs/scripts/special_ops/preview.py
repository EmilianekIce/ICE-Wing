"""Orthographic inspection of the same triangles and atlas as in the pack."""
import moderngl as gl
import numpy as np
from PIL import Image


def render(path, faces, normals, texture, uv):
    ctx = gl.create_standalone_context()
    prog = ctx.program(vertex_shader="""#version 330
        in vec3 position, normal;
        in vec2 texcoord;
        uniform mat3 basis;
        uniform vec3 center;
        uniform float scale;
        out vec3 n;
        out vec2 tex;
        void main(){
            vec3 p = (basis * position - center) * scale;
            gl_Position = vec4(p.xy, -p.z * .24, 1.);
            n = basis * normal;
            tex = texcoord;
        }""", fragment_shader="""#version 330
        uniform sampler2D enamel;
        in vec3 n;
        in vec2 tex;
        out vec4 pixel;
        void main(){
            vec3 N=normalize(n);
            vec3 albedo=pow(texture(enamel,tex).rgb,vec3(2.2));
            vec3 L=normalize(vec3(-.5, .82, .72));
            float sun=max(0.,dot(N,L));
            float rim=max(0.,dot(N,normalize(vec3(.77,.37,-.31))));
            float spec=pow(max(0.,dot(N,normalize(L+vec3(0,0,1)))),22.);
            vec3 rgb=albedo*(vec3(.39,.42,.49) + sun * vec3(.91,.85,.77) + rim * vec3(.5,.76,1.));
            rgb += spec * .047 + pow(rim,9.)*vec3(.08,.14,.21);
            pixel=vec4(pow(rgb, vec3(1./2.2)),1.);
        }""")
    vbo = ctx.buffer(np.dstack((faces, np.broadcast_to(normals[:,None,:],faces.shape), uv)).astype('f4'))
    vao = ctx.vertex_array(prog, [(vbo,'3f 3f 2f','position','normal','texcoord')])
    atlas = ctx.texture((texture.shape[1], texture.shape[0]), 3, texture.tobytes())
    atlas.build_mipmaps()
    atlas.use()
    width = 1280
    fb = ctx.simple_framebuffer((width,width))
    fb.use()
    ctx.enable(gl.DEPTH_TEST | gl.CULL_FACE)
    panels = Image.new('RGB',(width,width))
    for k, view in enumerate([(-.63,.66,-.83), (0,1,0), (.7,.41,1), (1,.12,-.14)]):
        z = np.array(view)/np.linalg.norm(view)
        x = np.cross((0,1,0) if k!=1 else (0,0,-1), z)
        x /= np.linalg.norm(x)
        basis = np.stack((x, np.cross(z,x), z))
        all_pts = faces.reshape(-1,3) @ basis.T
        prog['basis'].write(basis.T.astype('f4').tobytes())
        prog['scale'].value = 1.86 / np.ptp(all_pts[:,:2], axis=0).max()
        prog['center'].value = tuple((all_pts.max(axis=0)+all_pts.min(axis=0))*.5)
        fb.clear(.075,.104,.14)
        vao.render()
        frame = Image.frombytes('RGB',(width,width),fb.read(), 'raw', 'RGB', 0, -1)
        panels.paste(frame.resize((width//2,width//2),Image.Resampling.LANCZOS),
                     ((k%2)*width//2,(k//2)*width//2))
    panels.save(path)
    ctx.release()
