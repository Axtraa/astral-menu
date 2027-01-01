#version 330
uniform sampler2D InSampler;
layout(std140) uniform HorizonModEffect { vec4 Cue; };
layout(location = 0) in vec2 texCoord;
layout(location = 0) out vec4 fragColor;
void main() {
    vec4 c = texture(InSampler, texCoord);
    vec3 lifted = pow(c.rgb, vec3(Cue.x));
    // Blend most of the lift in, but keep a fifth of the original so bright
    // surfaces (snow, quartz) keep their texture instead of clipping to white.
    vec3 result = mix(c.rgb, lifted, 0.8);
    fragColor = vec4(result, c.a);
}
