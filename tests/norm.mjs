// The only words the look may change. Anything else is a failure.
const P='Forged|Wove|Composed|Orbited|Tuned|Crafted|Mapped|Refined|Shaped|Charted|Distilled|Assembled|Polished|Sculpted|Synthesized|Navigated|Brewed|Engineered|Illuminated|Harmonized',A='Forging|Weaving|Composing|Orbiting|Tuning|Crafting|Mapping|Refining|Shaping|Charting|Distilling|Assembling|Polishing|Sculpting|Synthesizing|Navigating|Brewing|Engineering|Illuminating|Harmonizing'
export const norm=l=>{l=l.replace(/\u200b/g,'')
 // The top row of the avatar.
 if(/^[\s▀▄]+$/.test(l))return ''
 // The greeting next to it.
 if(/^[\s▀▄█▐▌▝▘▗▖]*Good (morning|afternoon|evening)(, .{1,24})?\s*$/.test(l))return ''
 if(/>_ OpenAI Codex|Codex Code|Moonstone \d/.test(l))return 'HEADER '+(/v[\d.]+[\w.-]*/.exec(l)?.[0]??'')
 l=l.replace(/^(\s*)[▐▝▛▜█▀▘▞▚▟▙▄▌]+[▐▝▛▜█▀▘ ]*(.*· )?OpenAI Codex\s*$/,'').replace(/^\s*[▐▝▛▜█▀▘ ]{3,}\s{2,}(\S.*)$/,'$1')
 l=l.replace(/[─━▔╌]{6,}/g,'').replace(/[❯›]/g,'>').replace(/[⏺●•◦·✢✳✶✻✽☾○◔◑◕]/g,'*').replace(/⎿/g,'└').replace(/⏸ /g,'').replace(/▎/g,'>')
 l=l.replace(new RegExp(`^\\* (${A})…`),'* Working').replace(new RegExp(`^\\s?(\\*|▸|▾) (${P}) for (\\S.*?)( \\* (?:done )?(.+?))?\\s*$`),(m,a,b,t,c,d)=>`${a==='*'?'':a}Worked for ${t}${d?' * '+d:''}`).replace(/^  Worked for/,'Worked for').replace(/^(▸|▾) Worked/,'$1Worked')
 l=l.replace(/^\* (Update|Write|Delete)(?:\((.+)\)| (\d+ files?)) (\+\d+) (-\d+)\s*$/,(m,v,n,f,x,y)=>`* ${{Update:'Edited',Write:'Added',Delete:'Deleted'}[v]} ${n??f} (${x} ${y})`).replace(/^\* Bash\((.*)\)\s*$/,'* Ran $1').replace(/^\* Read\((.*)\)\s*$/,'* Viewed image $1')
 return l.replace(/\s+/g,'')}
