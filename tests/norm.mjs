// The only words the look may change. Anything else is a failure.
const P='Forged|Wove|Composed|Orbited|Tuned|Crafted|Mapped|Refined|Shaped|Charted|Distilled|Assembled|Polished|Sculpted|Synthesized|Navigated|Brewed|Engineered|Illuminated|Harmonized',A='Forging|Weaving|Composing|Orbiting|Tuning|Crafting|Mapping|Refining|Shaping|Charting|Distilling|Assembling|Polishing|Sculpting|Synthesizing|Navigating|Brewing|Engineering|Illuminating|Harmonizing'
export const norm=l=>{l=l.replace(/\u200b/g,'')
 // The faint stars and the logo of Codex.
 l=l.replace(/[\u2800-\u28ff]/g,' ')
 // The top row of the avatar.
 if(/^[\s▀▄]+$/.test(l))return ''
 // The greeting next to it.
 if(/^[\s▀▄█▐▌▝▘▗▖]*(Good (?:morning|afternoon|evening)|Up late)(, .{1,24})?\s*$/.test(l))return ''
 if(/>_ OpenAI Codex|Codex Code|Moonstone \d/.test(l))return 'HEADER '+(/v[\d.]+[\w.-]*/.exec(l)?.[0]??'')
 l=l.replace(/^(\s*)[▐▝▛▜█▀▘▞▚▟▙▄▌]+[▐▝▛▜█▀▘ ]*(.*· )?OpenAI Codex\s*$/,'').replace(/^\s*[▐▝▛▜█▀▘ ]{3,}\s{2,}(\S.*)$/,'$1')
 // What Moonstone says on the line above the input.
 l=l.replace(/ ((?:\/chats left side · )?(?:\/panel right side · )?Ctrl\+K menu|\/panel · hide or show the right side|\/chats · your earlier chats, on the left|esc again to clear|cleared · ↑ brings it back|\/talk · speak with .{1,24}, hands-free|\/voice is Codex's own · \/talk is .{1,24}) ─*\s*$/,'')
 // What Moonstone counts behind the time of a turn.
 l=l.replace(/ [·*] \d+ steps?( [·*] \d+ files? \+\d+ [−-]\d+)? [·*] (show|hide)\s*$/,'')
 l=l.replace(/[─━▔╌]{6,}/g,'').replace(/[❯›]/g,'>').replace(/[⏺●•◦·✢✳✶✻✽☾○◔◑◕]/g,'*').replace(/⎿/g,'└').replace(/⏸ /g,'').replace(/▎/g,'>')
 l=l.replace(new RegExp(`^[* ] (${A})…`),'* Working').replace(new RegExp(`^\\s?(\\*|▸|▾) (${P}) for (\\S.*?)( \\* (?:done )?(.+?))?\\s*$`),(m,a,b,t,c,d)=>`${a==='*'?'':a}Worked for ${t}${d?' * '+d:''}`).replace(/^  Worked for/,'Worked for').replace(/^(▸|▾) Worked/,'$1Worked')
 l=l.replace(/^\* (Update|Write|Delete)(?:\((.+)\)| (\d+ files?)) (\+\d+) (-\d+)\s*$/,(m,v,n,f,x,y)=>`* ${{Update:'Edited',Write:'Added',Delete:'Deleted'}[v]} ${n??f} (${x} ${y})`).replace(/^\* Bash\((.*)\)\s*$/,'* Ran $1').replace(/^\* Read\((.*)\)\s*$/,'* Viewed image $1')
 // The small face takes the place of the dot in front of an answer.
 return l.replace(/\s+/g,'').replace(/^\*/,'')}
