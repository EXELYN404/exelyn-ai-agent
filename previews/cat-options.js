const W=20,H=18;
const STYLE_ORDER=['mochi','nox','tora','byte'];
const STATES=['idle','thinking','working','done','error'];
const STATE_LABEL={idle:'IDLE',thinking:'THINKING',working:'WORKING',done:'DONE',error:'DENIED'};
const ROLE_NAMES=['lead','architect','frontend','backend','researcher','qa'];
const ROLE_COLORS={
  lead:      {fur:'#cbd5e1',shade:'#94a3b8',light:'#f1f5f9',chest:'#f8fafc',eye:'#22d3ee',pupil:'#0f172a',accent:'#22d3ee'},
  architect: {fur:'#c4b5fd',shade:'#8b5cf6',light:'#ede9fe',chest:'#f5f3ff',eye:'#a78bfa',pupil:'#1e1b2e',accent:'#a78bfa'},
  frontend:  {fur:'#f9a8d4',shade:'#ec4899',light:'#fce7f3',chest:'#fff1f2',eye:'#fb7185',pupil:'#2a1020',accent:'#f472b6'},
  backend:   {fur:'#6ee7b7',shade:'#10b981',light:'#d1fae5',chest:'#ecfdf5',eye:'#34d399',pupil:'#052e26',accent:'#10b981'},
  researcher:{fur:'#7dd3fc',shade:'#0ea5e9',light:'#e0f2fe',chest:'#f0f9ff',eye:'#38bdf8',pupil:'#082f49',accent:'#38bdf8'},
  qa:        {fur:'#fcd34d',shade:'#f59e0b',light:'#fef3c7',chest:'#fffbeb',eye:'#fbbf24',pupil:'#2b1b04',accent:'#f59e0b'}
};
const STYLES={
  mochi:{
    name:'MOCHI', tag:'soft tabby', accent:'#f59e0b', glow:'rgba(245,158,11,.13)',
    desc:'Bentuk bulat, kuping pendek, bulu krem-oranye dengan loreng lembut. Paling ramah dan mudah dibaca di sidebar.',
    base:{outline:'#2a1d16',fur:'#e9b072',shade:'#c98a4b',light:'#f8d7a6',chest:'#fff1d6',eye:'#4e9f63',pupil:'#15251a',nose:'#d9776d',patch:'#b96b37',whisker:'#f8e7d2',accent:'#f59e0b'},
    ear:'round',tail:'curl',body:'round',pattern:'tabby'
  },
  nox:{
    name:'NOX', tag:'sleek tuxedo', accent:'#22d3ee', glow:'rgba(34,211,238,.13)',
    desc:'Siluet tinggi dan tajam, kuping panjang, tuxedo hitam dengan dada putih. Cocok untuk kesan fokus dan serius.',
    base:{outline:'#07080c',fur:'#2c3040',shade:'#181a24',light:'#4a5068',chest:'#edf1f7',eye:'#67e8f9',pupil:'#06121a',nose:'#f472b6',patch:'#11131c',whisker:'#dbeafe',accent:'#67e8f9'},
    ear:'tall',tail:'long',body:'slim',pattern:'tuxedo'
  },
  tora:{
    name:'TORA', tag:'fluffy calico', accent:'#fb7185', glow:'rgba(251,113,133,.12)',
    desc:'Pipi lebar, badan kekar, dan bulu calico tiga warna. Paling ekspresif dan “fluffy” di antara keempat opsi.',
    base:{outline:'#2b1a18',fur:'#f3dcc0',shade:'#d8b795',light:'#fff3e2',chest:'#fff8ef',eye:'#38bdf8',pupil:'#0b2533',nose:'#f08a7e',patch:'#e07a3f',whisker:'#fff1dc',accent:'#fb7185'},
    ear:'wide',tail:'plume',body:'wide',pattern:'calico'
  },
  byte:{
    name:'BYTE', tag:'angular cybercat', accent:'#a78bfa', glow:'rgba(167,139,250,.13)',
    desc:'Kepala angular, satu kuping ternotch, aksen neon dan collar glow. Paling “developer terminal” dan futuristic.',
    base:{outline:'#07090e',fur:'#3a4254',shade:'#232a3a',light:'#59647d',chest:'#182030',eye:'#22d3ee',pupil:'#021318',nose:'#a78bfa',patch:'#1a2333',whisker:'#93c5fd',accent:'#a78bfa'},
    ear:'notch',tail:'wire',body:'angular',pattern:'cyber'
  }
};

function clamp(v,a,b){return Math.max(a,Math.min(b,v))}
function blankMask(){return Array.from({length:H},()=>Array(W).fill(false))}
function mset(m,x,y){if(x>=0&&x<W&&y>=0&&y<H)m[y][x]=true}
function mrect(m,x,y,w,h){for(let yy=y;yy<y+h;yy++)for(let xx=x;xx<x+w;xx++)mset(m,xx,yy)}
function mround(m,x,y,w,h,r){
  for(let yy=y;yy<y+h;yy++)for(let xx=x;xx<x+w;xx++){
    const cx=clamp(xx,x+r,x+w-1-r), cy=clamp(yy,y+r,y+h-1-r);
    if((xx-cx)**2+(yy-cy)**2 <= r*r+0.4) mset(m,xx,yy);
  }
}
function mtri(m,p1,p2,p3){
  const minX=Math.floor(Math.min(p1[0],p2[0],p3[0])), maxX=Math.ceil(Math.max(p1[0],p2[0],p3[0]));
  const minY=Math.floor(Math.min(p1[1],p2[1],p3[1])), maxY=Math.ceil(Math.max(p1[1],p2[1],p3[1]));
  const s=(p,q,r)=>(p[0]-r[0])*(q[1]-r[1])-(q[0]-r[0])*(p[1]-r[1]);
  for(let y=minY;y<=maxY;y++)for(let x=minX;x<=maxX;x++){
    const p=[x+0.5,y+0.5];
    const d1=s(p,p1,p2), d2=s(p,p2,p3), d3=s(p,p3,p1);
    const neg=(d1<0)||(d2<0)||(d3<0), pos=(d1>0)||(d2>0)||(d3>0);
    if(!(neg&&pos)) mset(m,x,y);
  }
}
function mline(m,pts,width){
  for(let i=0;i<pts.length-1;i++){
    const [x0,y0]=pts[i],[x1,y1]=pts[i+1];
    const steps=Math.max(1,Math.round(Math.hypot(x1-x0,y1-y0)*2));
    for(let s=0;s<=steps;s++){
      const x=Math.round(x0+(x1-x0)*s/steps), y=Math.round(y0+(y1-y0)*s/steps);
      for(let ox=0;ox<width;ox++)for(let oy=0;oy<width;oy++)mset(m,x+ox,y+oy);
    }
  }
}

function buildMask(style,state,frame){
  const m=blankMask();
  const tailShift=(frame%2===0)?0:1;
  if(style.tail==='curl') mline(m,[[12,13],[15,13],[17,12],[18,10+tailShift]],2);
  else if(style.tail==='long') mline(m,[[12,12],[15,12],[17,10],[17,7],[19,6+tailShift]],2);
  else if(style.tail==='plume') mline(m,[[12,13],[15,13],[17,11],[18,8+tailShift],[17,7]],3);
  else mline(m,[[12,11],[15,11],[16,9],[18,6+tailShift]],2);
  if(style.body==='wide') mround(m,4,9,11,7,2);
  else if(style.body==='slim') mround(m,5,9,9,8,2);
  else mround(m,5,9,9,7,2);
  mrect(m,5,15,9,1);
  mround(m,3,3,14,8,2);
  if(style.ear==='tall'){mtri(m,[3,4],[4,-1],[6,4]);mtri(m,[13,4],[15,-1],[16,4]);}
  else if(style.ear==='wide'){mtri(m,[1,4],[3,0],[7,4]);mtri(m,[12,4],[16,0],[18,4]);mrect(m,2,5,1,4);mrect(m,17,5,1,4);}
  else if(style.ear==='notch'){mtri(m,[3,4],[4,-1],[6,4]);mtri(m,[13,4],[15,0],[16,4]);m[1][15]=false;m[2][15]=false;}
  else {mtri(m,[2,4],[4,0],[7,4]);mtri(m,[12,4],[15,0],[17,4]);}
  return m;
}

function compose(style,state,frame){
  const m=buildMask(style,state,frame);
  const g=Array.from({length:H},()=>Array(W).fill('.'));
  for(let y=0;y<H;y++)for(let x=0;x<W;x++){
    if(!m[y][x])continue;
    const edge=(x===0||x===W-1||y===0||y===H-1||!m[y-1][x]||!m[y+1][x]||!m[y][x-1]||!m[y][x+1]);
    g[y][x]=edge?'D':'F';
  }
  for(let y=0;y<H;y++)for(let x=0;x<W;x++){
    if(g[y][x]!=='F')continue;
    const right=(x+1<W?g[y][x+1]:'D'), down=(y+1<H?g[y+1][x]:'D');
    if(right==='D'||down==='D')g[y][x]='S';
    else if((y<=5&&x<9)||(y===10&&x<9))g[y][x]='L';
  }
  for(let y=9;y<=10;y++)for(let x=7;x<=12;x++)if(g[y][x]!=='.')g[y][x]='C';
  for(let y=10;y<=14;y++)for(let x=8;x<=12;x++)if(g[y][x]==='F'||g[y][x]==='S')g[y][x]='C';
  if(style.pattern==='tuxedo')for(let y=11;y<=14;y++)for(let x=7;x<=13;x++)if(g[y][x]!=='.')g[y][x]='C';
  if(style.pattern==='tabby'){
    for(const x of [7,9,11]){if(g[4][x]!=='.')g[4][x]='S';if(g[5][x]!=='.')g[5][x]='S';}
    for(const y of [11,13])for(const x of [5,6])if(g[y][x]==='F')g[y][x]='S';
  }
  if(style.pattern==='calico'){
    for(let y=4;y<=6;y++)for(let x=4;x<=6;x++)if(g[y][x]==='F'||g[y][x]==='L')g[y][x]='P';
    for(let y=11;y<=13;y++)for(let x=5;x<=7;x++)if(g[y][x]==='F'||g[y][x]==='S')g[y][x]='P';
  }
  if(style.pattern==='cyber'){
    for(let x=6;x<=13;x++)if(g[11][x]!=='.')g[11][x]='A';
    for(const x of [4,15])if(g[1][x]!=='.')g[1][x]='A';
  }
  return g;
}

function plot(ctx,x,y,color,scale,alpha=1){
  ctx.globalAlpha=alpha; ctx.fillStyle=color; ctx.fillRect(x*scale,y*scale,scale,scale); ctx.globalAlpha=1;
}
function drawFace(ctx,style,state,scale,frame){
  const p=style.base;
  const blink=(state==='idle'&&frame>20&&frame%17===0);
  const eye=(x,y)=>{
    const d=(dx,dy,c,a=1)=>plot(ctx,x+dx,y+dy,c,scale,a);
    if(state==='error'){
      for(const [dx,dy] of [[0,0],[1,1],[2,2],[3,3],[3,0],[2,1],[1,2],[0,3]]) d(dx,dy,p.outline);
      return;
    }
    if(state==='done'){
      d(1,0,p.outline); d(2,0,p.outline); d(0,1,p.outline); d(3,1,p.outline);
      return;
    }
    if(state==='thinking'){
      d(1,0,p.pupil); d(2,0,p.pupil); d(1,1,p.eye); d(2,1,p.eye);
      d(1,2,p.eye); d(2,2,p.eye); d(1,3,p.eye); d(2,3,p.eye);
      return;
    }
    if(state==='working'){
      d(1,0,p.outline); d(2,0,p.outline);
      d(0,1,p.eye); d(1,1,p.eye); d(2,1,p.eye); d(3,1,p.eye);
      d(0,2,p.eye); d(1,2,p.pupil); d(2,2,p.pupil); d(3,2,p.eye);
      d(1,3,p.eye); d(2,3,p.eye);
      return;
    }
    if(blink){
      d(0,2,p.outline); d(1,2,p.outline); d(2,2,p.outline); d(3,2,p.outline);
      return;
    }
    d(1,0,p.outline); d(2,0,p.outline);
    d(0,1,p.outline); d(1,1,p.light,.9); d(2,1,p.eye); d(3,1,p.outline);
    d(0,2,p.outline); d(1,2,p.eye); d(2,2,p.pupil); d(3,2,p.outline);
    d(1,3,p.eye); d(2,3,p.eye);
  };
  eye(5,5); eye(11,5);
  plot(ctx,9,9,p.nose,scale); plot(ctx,10,9,p.nose,scale);
  plot(ctx,10,10,p.outline,scale,0.5);
  if(state==='done'){
    plot(ctx,9,11,p.outline,scale); plot(ctx,10,12,p.outline,scale); plot(ctx,11,11,p.outline,scale);
  }else if(state==='error'){
    plot(ctx,9,12,p.outline,scale); plot(ctx,10,12,p.outline,scale); plot(ctx,11,12,p.outline,scale);
  }else if(state==='thinking'){
    plot(ctx,10,11,p.outline,scale);
  }else if(state==='working'){
    plot(ctx,8,11,p.outline,scale); plot(ctx,9,11,p.outline,scale); plot(ctx,10,11,p.outline,scale); plot(ctx,11,11,p.outline,scale);
  }else{
    plot(ctx,9,11,p.outline,scale); plot(ctx,10,12,p.outline,scale); plot(ctx,11,11,p.outline,scale);
  }
  for(const [x0,y0,x1,y1] of [[5,9,2,8],[14,9,17,8]]){
    const steps=Math.max(Math.abs(x1-x0),Math.abs(y1-y0));
    for(let s=0;s<=steps;s++)plot(ctx,Math.round(x0+(x1-x0)*s/steps),Math.round(y0+(y1-y0)*s/steps),p.whisker,scale,.3);
  }
}
function spark(ctx,x,y,scale,color,alpha){
  plot(ctx,x,y-1,color,scale,alpha); plot(ctx,x-1,y,color,scale,alpha); plot(ctx,x,y,color,scale,alpha); plot(ctx,x+1,y,color,scale,alpha); plot(ctx,x,y+1,color,scale,alpha);
}
function drawEffects(ctx,style,state,scale,frame){
  const p=style.base;
  if(state==='thinking'){
    const a=.42+.4*Math.sin(frame*.8);
    for(let i=0;i<3;i++) plot(ctx,15+i,1,p.accent,scale,Math.max(0,a-i*.1));
  }else if(state==='working'){
    plot(ctx,2,2,p.accent,scale,.95); plot(ctx,1,3,p.accent,scale,.8); plot(ctx,3,3,p.accent,scale,.8);
    plot(ctx,1,1,p.accent,scale,.55); plot(ctx,3,1,p.accent,scale,.55);
  }else if(state==='done'){
    const a=.5+.5*Math.sin(frame*.9);
    spark(ctx,2,5,scale,'#fef08a',a); spark(ctx,17,3,scale,'#fef08a',a*.7); spark(ctx,16,14,scale,'#fef08a',a*.5);
  }else if(state==='error'){
    plot(ctx,16,5,'#f87171',scale,.9); plot(ctx,16,6,'#f87171',scale,.8); plot(ctx,15,7,'#f87171',scale,.55);
  }
}
function drawCat(canvas,styleKey,palette,state,frame,scale){
  const style=STYLES[styleKey];
  const s={...style,base:{...style.base,...palette}};
  const g=compose(s,state,frame);
  canvas.width=W*scale; canvas.height=H*scale;
  const ctx=canvas.getContext('2d'); ctx.imageSmoothingEnabled=false;
  const colors={D:s.base.outline,F:s.base.fur,S:s.base.shade,L:s.base.light,C:s.base.chest,P:s.base.patch,A:s.base.accent};
  const bob=state==='working'?[0,-1,-2,-1][frame%4]:state==='done'?[0,-2,-1,-2][frame%4]:state==='thinking'?0:(frame%4===0?0:-1);
  const shake=state==='error'?((frame%2===0)?-1:1):0;
  ctx.save(); ctx.translate(shake*scale,bob*scale);
  for(let y=0;y<H;y++)for(let x=0;x<W;x++){
    const c=g[y][x]; if(c==='.')continue;
    plot(ctx,x,y,colors[c]||s.base.fur,scale);
  }
  drawFace(ctx,s,state,scale,frame);
  ctx.restore();
  drawEffects(ctx,s,state,scale,frame);
}
function rolePalette(styleKey,role){
  const base=STYLES[styleKey].base;
  const rc=ROLE_COLORS[role];
  return {...base,fur:rc.fur,shade:rc.shade,light:rc.light,chest:rc.chest,eye:rc.eye,pupil:rc.pupil,accent:rc.accent,patch:rc.shade};
}

let autoDemo=true;
let frameCount=0;
const cardState={};

function buildCard(key,idx){
  const s=STYLES[key];
  const el=document.createElement('article');
  el.className='card';
  el.dataset.style=key;
  el.style.setProperty('--accent',s.accent);
  el.style.setProperty('--glow',s.glow);
  el.innerHTML=`
    <div class="inner">
      <div class="stage">
        <div class="badge"><i></i><span>IDLE</span></div>
        <canvas data-big aria-label="${s.name} animated cat"></canvas>
      </div>
      <div class="body">
        <div class="head"><div><div class="num">OPTION 0${idx+1}</div><h3>${s.name}</h3></div><span class="tag">${s.tag}</span></div>
        <p class="desc">${s.desc}</p>
        <div class="label">Agent palettes</div>
        <div class="roles">${ROLE_NAMES.map(r=>`<div class="role"><canvas data-role="${r}" aria-label="${r}"></canvas><span>${r}</span></div>`).join('')}</div>
        <div class="label">States</div>
        <div class="states">${STATES.map(st=>`<div class="state"><canvas data-statecanvas="${st}" aria-label="${st}"></canvas><b>${STATE_LABEL[st]}</b></div>`).join('')}</div>
        <div class="actions"><button class="choose">Pilih arah ini</button><div class="statesBtns">${STATES.map(st=>`<button class="stbtn" data-state="${st}">${st}</button>`).join('')}</div></div>
      </div>
    </div>`;
  document.getElementById('grid').appendChild(el);
  for(const r of ROLE_NAMES) drawCat(el.querySelector(`[data-role="${r}"]`),key,rolePalette(key,r),'idle',0,2);
  for(const st of STATES) drawCat(el.querySelector(`[data-statecanvas="${st}"]`),key,s.base,st,0,2);
  el.querySelector('.choose').addEventListener('click',()=>selectStyle(key));
  el.querySelectorAll('.stbtn').forEach(btn=>btn.addEventListener('click',()=>{
    autoDemo=false;
    document.getElementById('autoBtn').textContent='RESUME LIVE DEMO';
    cardState[key]=btn.dataset.state;
    render();
  }));
  cardState[key]='idle';
  return el;
}
function render(){
  for(const key of STYLE_ORDER){
    const card=document.querySelector(`[data-style="${key}"]`);
    if(!card)continue;
    const state=cardState[key]||'idle';
    drawCat(card.querySelector('[data-big]'),key,STYLES[key].base,state,frameCount+STYLE_ORDER.indexOf(key)*4,12);
    const badge=card.querySelector('.badge span');
    if(badge)badge.textContent=STATE_LABEL[state];
    card.querySelectorAll('.stbtn').forEach(b=>b.classList.toggle('on',b.dataset.state===state));
  }
}
function selectStyle(key){
  document.querySelectorAll('.card').forEach(c=>c.classList.toggle('selected',c.dataset.style===key));
  document.getElementById('selectedNote').innerHTML=`<span class="selectedNote">dipilih: ${STYLES[key].name}</span>`;
}
STYLE_ORDER.forEach((k,i)=>buildCard(k,i));
selectStyle('byte');
let stateIndex=0;
function tick(){
  frameCount++;
  if(autoDemo&&frameCount%15===0){
    stateIndex=(stateIndex+1)%STATES.length;
    STYLE_ORDER.forEach(k=>cardState[k]=STATES[stateIndex]);
  }
  render();
}
setInterval(tick,130);
document.getElementById('autoBtn').addEventListener('click',()=>{
  autoDemo=!autoDemo;
  document.getElementById('autoBtn').textContent=autoDemo?'PAUSE LIVE DEMO':'RESUME LIVE DEMO';
});
