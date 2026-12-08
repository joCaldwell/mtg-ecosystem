import { useState } from "react";
import { api, errorWords } from "../../api/client.ts";
import { useSession } from "../../app/Session.tsx";
import { Button, Icon, Dialog, ErrorLine, Field, Row, Stack, Text, TextField, useToast } from "../../ui/index.ts";
export function AccountCard() {
  const {session} = useSession(), user=session.user!;
  const [confirm,setConfirm]=useState(false),[handle,setHandle]=useState(""),[error,setError]=useState<string|null>(null),[busy,setBusy]=useState(false);
  const {toast}=useToast();
  const failed=(message:string,retry:()=>void)=>toast(message,{tone:"error",action:{label:"Try again",onAction:retry}});
  async function download() {
    setBusy(true);
    try {
      const data=await api.exportAccount(), url=URL.createObjectURL(new Blob([JSON.stringify(data,null,2)],{type:"application/json"}));
      const a=document.createElement("a"); a.href=url;a.download=`deck-builder-${user.handle}.json`;a.click();setTimeout(()=>URL.revokeObjectURL(url),1000);
    } catch(e){failed(`Couldn't export your data. ${errorWords(e)}`,download);} finally{setBusy(false);}
  }
  async function remove() {setBusy(true);setError(null);try{await api.deleteAccount(handle);location.assign("/signin");}catch(e){setError(`Couldn't delete your account. ${errorWords(e)}`);}finally{setBusy(false);}}
  async function signOut(){try{await api.signOut();location.assign("/signin");}catch(e){failed(`Couldn't sign out. ${errorWords(e)}`,signOut);}}
  return <section><Stack gap={4}>
    <Text as="h2" size="lg" weight="bold">Account · @{user.handle}</Text>
    <Text tone="muted">{user.display_name}</Text>
    <Row gap={3} wrap><Button onClick={download} disabled={busy}>Export all my data</Button><Button onClick={signOut} disabled={busy}>Sign out</Button><Button tone="cut" icon={<Icon name="trash" />} disabled={!user.can_delete || busy} onClick={()=>setConfirm(true)}>Delete account</Button></Row>
    {user.deletion_reason && <Text tone="muted" size="sm">{user.deletion_reason}</Text>}
  </Stack>{confirm && <Dialog title="Delete your account?" width="sm" onClose={()=>setConfirm(false)} footer={<><Button variant="ghost" data-autofocus onClick={()=>setConfirm(false)}>Keep account</Button><Button variant="primary" tone="cut" onClick={remove} disabled={handle !== user.handle || busy}>Delete account</Button></>}>
    <Stack gap={4}><Text>Every deck, memory and credential goes for good; export first for a copy.</Text><Field label={`Type ${user.handle} to confirm`}><TextField value={handle} onChange={e=>setHandle(e.target.value)} /></Field>{error && <ErrorLine>{error}</ErrorLine>}</Stack>
  </Dialog>}</section>;
}
