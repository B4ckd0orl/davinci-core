// BEGIN UPDATES CLIENT
var updateChecker=DavinciUpdates.createChecker(function(url,options){return fetch(url,options);},{onchange:function(){renderUpdateStatus();}});
var updateAutoInterval=30*60*1000;
function updateVersion(){return state&&typeof state.version==='string'?state.version:null;}
function updateLabel(s){return s.phase==='available'?'Update available':s.phase==='checking'?'Checking updates…':s.phase==='current'?'No newer update':s.phase==='error'?'Check unavailable':'Updates';}
function renderUpdateStatus(){
  var s=updateChecker.snapshot();setText($('update-label'),updateLabel(s));$('update-dot').hidden=s.phase!=='available';
  $('update-check').classList.toggle('has-update',s.phase==='available');$('update-check').setAttribute('title',t(updateLabel(s)));
  if(!$('utility-dialog').hidden&&$('utility-dialog').dataset.kind==='updates')renderUpdateBody();
}
function maybeCheckUpdates(online){
  var current=updateVersion(),s=updateChecker.snapshot();renderUpdateStatus();
  if(online&&DavinciUpdates.version(current)&&!s.loading&&(current!==s.current||!s.lastAttempt||Date.now()-s.lastAttempt>=updateAutoInterval))updateChecker.check(current);
}
function openUpdates(){
  if(modalOpen())closeModal();utilityOpener=document.activeElement;$('utility-dialog').dataset.kind='updates';$('utility-dialog').hidden=false;$('utility-body')._updateSig=null;
  setText($('utility-title'),'DAVVINCI CORE updates');renderUpdateBody();syncInert();$('utility-close').focus();
  var s=updateChecker.snapshot();if(!s.lastAttempt||s.current!==updateVersion())updateChecker.check(updateVersion());
}
// --- Push the published ELF to the console (R3) ---
// The GitHub asset sends no Access-Control-Allow-Origin, so fetch() of the ELF always fails
// CORS in the console browser: the file is downloaded on the PC (or here, via the Download ELF
// link) and picked from disk instead. The digest published for the asset is recomputed on the
// bytes that are actually sent and re-checked by the payload before it swaps its copy.
var updatePush={state:'idle',detail:'',total:0,loaded:0,percent:0,tag:''};
// One-shot SHA-256 (FIPS 180-4) over an ArrayBuffer: no dependency, no secure-context API
// (crypto.subtle is unavailable on an insecure origin, and the UI is plain http on the LAN).
function sha256Hex(buffer){
  var K=[0x428a2f98,0x71374491,0xb5c0fbcf,0xe9b5dba5,0x3956c25b,0x59f111f1,0x923f82a4,0xab1c5ed5,
    0xd807aa98,0x12835b01,0x243185be,0x550c7dc3,0x72be5d74,0x80deb1fe,0x9bdc06a7,0xc19bf174,
    0xe49b69c1,0xefbe4786,0x0fc19dc6,0x240ca1cc,0x2de92c6f,0x4a7484aa,0x5cb0a9dc,0x76f988da,
    0x983e5152,0xa831c66d,0xb00327c8,0xbf597fc7,0xc6e00bf3,0xd5a79147,0x06ca6351,0x14292967,
    0x27b70a85,0x2e1b2138,0x4d2c6dfc,0x53380d13,0x650a7354,0x766a0abb,0x81c2c92e,0x92722c85,
    0xa2bfe8a1,0xa81a664b,0xc24b8b70,0xc76c51a3,0xd192e819,0xd6990624,0xf40e3585,0x106aa070,
    0x19a4c116,0x1e376c08,0x2748774c,0x34b0bcb5,0x391c0cb3,0x4ed8aa4a,0x5b9cca4f,0x682e6ff3,
    0x748f82ee,0x78a5636f,0x84c87814,0x8cc70208,0x90befffa,0xa4506ceb,0xbef9a3f7,0xc67178f2];
  var H=[0x6a09e667,0xbb67ae85,0x3c6ef372,0xa54ff53a,0x510e527f,0x9b05688c,0x1f83d9ab,0x5be0cd19];
  var bytes=new Uint8Array(buffer),len=bytes.length;
  var total=len+9+((64-((len+9)%64))%64);
  var m=new Uint8Array(total);m.set(bytes);m[len]=0x80;
  var dv=new DataView(m.buffer);
  dv.setUint32(total-8,Math.floor(len/0x20000000));dv.setUint32(total-4,(len<<3)>>>0);
  var w=new Uint32Array(64);
  for(var i=0;i<total;i+=64){
    for(var j=0;j<16;j++)w[j]=dv.getUint32(i+j*4);
    for(var j=16;j<64;j++){
      var x=w[j-15],y=w[j-2];
      var s0=((x>>>7)|(x<<25))^((x>>>18)|(x<<14))^(x>>>3);
      var s1=((y>>>17)|(y<<15))^((y>>>19)|(y<<13))^(y>>>10);
      w[j]=(w[j-16]+s0+w[j-7]+s1)>>>0;
    }
    var a=H[0],b=H[1],c=H[2],d=H[3],e=H[4],f=H[5],g=H[6],h=H[7];
    for(var j=0;j<64;j++){
      var S1=((e>>>6)|(e<<26))^((e>>>11)|(e<<21))^((e>>>25)|(e<<7));
      var ch=(e&f)^((~e)&g);
      var t1=(h+S1+ch+K[j]+w[j])>>>0;
      var S0=((a>>>2)|(a<<30))^((a>>>13)|(a<<19))^((a>>>22)|(a<<10));
      var mj=(a&b)^(a&c)^(b&c);
      var t2=(S0+mj)>>>0;
      h=g;g=f;f=e;e=(d+t1)>>>0;d=c;c=b;b=a;a=(t1+t2)>>>0;
    }
    H[0]=(H[0]+a)>>>0;H[1]=(H[1]+b)>>>0;H[2]=(H[2]+c)>>>0;H[3]=(H[3]+d)>>>0;
    H[4]=(H[4]+e)>>>0;H[5]=(H[5]+f)>>>0;H[6]=(H[6]+g)>>>0;H[7]=(H[7]+h)>>>0;
  }
  var out='';
  for(var j=0;j<8;j++)out+=('00000000'+H[j].toString(16)).slice(-8);
  return out;
}
function updateFileInput(){
  var input=$('update-file-input');
  if(!input){
    input=document.createElement('input');input.type='file';input.id='update-file-input';input.hidden=true;
    input.accept='.elf,application/octet-stream';
    input.onchange=function(){var f=input.files&&input.files[0];input.value='';if(f)pushUpdateFile(f);};
    document.body.appendChild(input);
  }
  return input;
}
function updatePushFail(state,detail){
  updatePush={state:state,detail:detail||'',total:0,loaded:0,percent:0,tag:updatePush.tag};
  renderUpdateBody();
}
function pushUpdateFile(file){
  if(updatePush.state==='hashing'||updatePush.state==='uploading')return;
  var rel=updateChecker.snapshot().release;
  if(!rel)return;
  updatePush={state:'hashing',detail:'',total:file.size,loaded:0,percent:0,tag:rel.tag};
  renderUpdateBody();
  // Wrong file picked: fail before reading 17 MiB, with the reason the user can act on.
  if(rel.size&&file.size!==rel.size)return updatePushFail('failed','The selected file is not the published ELF.');
  var reader=new FileReader();
  reader.onerror=function(){updatePushFail('failed','The selected file could not be read.');};
  reader.onload=function(){
    var hex;
    try{hex=sha256Hex(reader.result);}catch(e){return updatePushFail('failed','The selected file could not be read.');}
    if(rel.digest&&('sha256:'+hex)!==rel.digest)return updatePushFail('mismatch','');
    var xhr=new XMLHttpRequest();
    xhr.open('POST','/api/update',true);
    xhr.setRequestHeader('Content-Type','application/octet-stream');
    xhr.setRequestHeader('X-Davinci-Sha256','sha256:'+hex);
    var lastPercent=-1;
    xhr.upload.onprogress=function(e){
      if(!e.lengthComputable)return;
      var pct=Math.min(100,Math.floor(e.loaded*100/e.total));
      if(pct===lastPercent)return;
      lastPercent=pct;updatePush.loaded=e.loaded;updatePush.percent=pct;
      if(updatePush.state==='uploading')renderUpdateBody();
    };
    xhr.onload=function(){
      if(xhr.status===200){updatePush={state:'done',detail:'',total:0,loaded:0,percent:100,tag:updatePush.tag};renderUpdateBody();return;}
      // The payload answers in English; map the cases the user can act on, keep the generic one
      // for the rest (the payload logs the exact reason to davinci-core.log).
      if(xhr.status===409)return updatePushFail('failed','Close the running game before updating.');
      if(xhr.status===413)return updatePushFail('failed','The file is too large to upload.');
      updatePushFail('failed','The upload could not be completed. Check the connection and try again.');
    };
    xhr.onerror=function(){updatePushFail('failed','The upload could not be completed. Check the connection and try again.');};
    updatePush.state='uploading';renderUpdateBody();
    xhr.send(reader.result);
  };
  reader.readAsArrayBuffer(file);
}
function updatePushStatus(){
  var p=updatePush;
  if(p.state==='hashing')return t('Verifying the selected file…');
  if(p.state==='uploading')return t('Uploading to the console…')+' '+p.percent+'%';
  if(p.state==='done')return t('Update saved. It starts on the next launch.');
  if(p.state==='mismatch')return t('The file does not match the published SHA-256. Nothing was installed.');
  if(p.state==='failed')return t(p.detail||'The upload could not be completed. Check the connection and try again.');
  return '';
}
function renderUpdateBody(){
  var s=updateChecker.snapshot(),body=$('utility-body'),signature=JSON.stringify([s.phase,s.current,s.checkedAt,s.error,s.release&&s.release.tag,updateVersion(),locale,updatePush.state,updatePush.detail,updatePush.percent]);if(body._updateSig===signature)return;body._updateSig=signature;var hadFocus=body.contains(document.activeElement);body.textContent='';setText($('utility-title'),'DAVVINCI CORE updates');
  body.appendChild(el('p','utility-lead',t('Current version')+': '+(updateVersion()||'—')));
  body.appendChild(el('h3',null,t(updateLabel(s))));
  var message=s.phase==='available'?'A newer published ELF is available.':s.phase==='current'?'No newer published ELF was found.':s.phase==='empty'?'No published ELF is available yet.':s.phase==='error'?(s.error==='rate-limit'?'GitHub request limit reached. Try again later.':'Could not check GitHub. Check your connection and try again.'):'Checks published releases on the official DAVVINCI CORE repository.';
  body.appendChild(el('p',null,t(message)));
  if(s.release&&s.phase==='available'){
    body.appendChild(el('p','mono',s.release.tag));if(s.release.prerelease)body.appendChild(el('p','update-beta',t('Pre-release')));
    var links=el('div','btns'),download=el('a','button primary',t('Download ELF'));download.href=s.release.url;download.target='_blank';download.rel='noopener noreferrer';links.appendChild(download);
    var notes=el('a','button',t('Release notes'));notes.href=s.release.page;notes.target='_blank';notes.rel='noopener noreferrer';links.appendChild(notes);body.appendChild(links);
    if(s.release.notes){
      var changelog=el('details','update-changelog');
      changelog.appendChild(el('summary',null,t('What changed in this release')));
      var pre=el('pre','mono',String(s.release.notes).replace(/\r\n/g,'\n').slice(0,4000));
      changelog.appendChild(pre);
      body.appendChild(changelog);
    }
    body.appendChild(el('p','language-note',t('Download the ELF, close games, then load it with your usual ELF loader.')));
    // Install straight from the console: pick the file just downloaded, the payload verifies
    // and swaps its own copy. Disabled while one push is in flight.
    var busy=updatePush.state==='hashing'||updatePush.state==='uploading';
    var push=el('button',busy?'button':'button primary',t('Install on console'));push.type='button';push.disabled=busy;
    push.onclick=function(){updateFileInput().click();};
    var pushWrap=el('div','btns');pushWrap.appendChild(push);body.appendChild(pushWrap);
    body.appendChild(el('p','language-note',t('Choose the ELF you downloaded. It is verified before it replaces the running copy.')));
  }
  if(updatePush.state!=='idle'){
    var status=el('p',updatePush.state==='done'?'update-beta':'language-note',updatePushStatus());
    status.setAttribute('role','status');body.appendChild(status);
  }
  if(s.checkedAt)body.appendChild(el('p','language-note',t('Last checked')+': '+new Date(s.checkedAt).toLocaleString()));
  var check=el('button',null,t(s.loading?'Checking updates…':'Check again'));check.type='button';check.disabled=s.loading||!DavinciUpdates.version(updateVersion());check.onclick=function(){updateChecker.check(updateVersion());};body.appendChild(check);
  if(hadFocus)$('utility-close').focus();
  if(!DavinciUpdates.version(updateVersion()))body.appendChild(el('p',null,t('Connect to the console to identify the current version.')));
}
$('update-check').onclick=openUpdates;
// END UPDATES CLIENT
