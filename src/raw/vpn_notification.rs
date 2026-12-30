use super::*;
use crate::raw::android::{NotificationImportance, ReportedChannelImportance};
const BUILDER: &CStr = c"android/app/Notification$Builder";
const PENDING: &CStr = c"android/app/PendingIntent";

impl<'a, 't> Jni<'a, 't> {
    pub(super) fn service_intent(
        &self,
        context: Obj,
        lane: &Lane,
        action: &str,
    ) -> Result<OwnedRef<'a, 't>> {
        let name = new_key(self.0, lane.class)?;
        let action = new_key(self.0, action)?;
        let it = self.construct(INTENT, c"(Ljava/lang/String;)V", &[obj(action.ptr)])?;
        self.call(
            it.ptr,
            INTENT,
            c"setClassName",
            c"(Landroid/content/Context;Ljava/lang/String;)Landroid/content/Intent;",
            &[obj(context), obj(name.ptr)],
        )?;
        Ok(it)
    }
    pub(super) fn channel(&self, context: Obj, lane: &Lane) -> Result<()> {
        let main = self
            .0
            .android_main_thread()?
            .ok_or(Error::InvalidNotification)?;
        // SAFETY: foreground Activity or the service on its main thread.
        let policy = unsafe {
            main.ensure_notification_channel(
                context,
                lane.channel,
                lane.label,
                NotificationImportance::Low,
            )?;
            main.app_notification_channel_policy(context, lane.channel)?
        };
        if !policy.app_notifications_enabled
            || matches!(
                policy.channel_importance,
                None | Some(ReportedChannelImportance::None)
            )
        {
            return Err(Error::InvalidNotification);
        }
        Ok(())
    }
    fn notification(
        &self,
        service: Obj,
        ticket: Ticket,
        note: &ForegroundNotification,
        closing: bool,
    ) -> Result<OwnedRef<'a, 't>> {
        let Ticket { lane, id } = ticket;
        let icon = self
            .0
            .find_class(c"android/R$drawable")?
            .static_int(c"stat_notify_sync")?;
        let channel = new_key(self.0, lane.channel)?;
        let b = self.construct(
            BUILDER,
            c"(Landroid/content/Context;Ljava/lang/String;)V",
            &[obj(service), obj(channel.ptr)],
        )?;
        let set = |name: &CStr, sig: &CStr, args: &[JValue]| {
            self.call(b.ptr, BUILDER, name, sig, args).map(drop)
        };
        let title = new_key(self.0, &note.title)?;
        let content = new_key(self.0, &note.text)?;
        let number = c"(I)Landroid/app/Notification$Builder;";
        let text = c"(Ljava/lang/CharSequence;)Landroid/app/Notification$Builder;";
        set(c"setSmallIcon", number, &[int(icon)])?;
        set(c"setContentTitle", text, &[obj(title.ptr)])?;
        set(c"setContentText", text, &[obj(content.ptr)])?;
        set(
            c"setOngoing",
            c"(Z)Landroid/app/Notification$Builder;",
            &[flag(true)],
        )?;
        if self.0.android_api_level()? >= 31 {
            set(c"setForegroundServiceBehavior", number, &[int(1)])?;
        }
        let pm = self.object(
            service,
            CONTEXT,
            c"getPackageManager",
            c"()Landroid/content/pm/PackageManager;",
        )?;
        let package = self.object(service, CONTEXT, c"getPackageName", c"()Ljava/lang/String;")?;
        let launch = self.call(
            pm.ptr,
            c"android/content/pm/PackageManager",
            c"getLaunchIntentForPackage",
            c"(Ljava/lang/String;)Landroid/content/Intent;",
            &[obj(package.ptr)],
        )?;
        self.call(
            launch.ptr,
            INTENT,
            c"addFlags",
            c"(I)Landroid/content/Intent;",
            &[int(0x24000000)],
        )?; // SINGLE_TOP | CLEAR_TOP
        let pending = |method: &CStr, intent: Obj| {
            self.static_call(
                PENDING,
                method,
                c"(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;",
                &[obj(service), int(0), obj(intent), int(0x0c000000)],
            )
        }; // UPDATE_CURRENT | IMMUTABLE
        let tap = pending(c"getActivity", launch.ptr)?;
        set(
            c"setContentIntent",
            c"(Landroid/app/PendingIntent;)Landroid/app/Notification$Builder;",
            &[obj(tap.ptr)],
        )?;
        let button = |action: &str, label: &str| -> Result<()> {
            let it = self.service_intent(service, lane, &format!("{action}:{id}"))?;
            let target = pending(c"getService", it.ptr)?;
            let label = new_key(self.0, label)?;
            set(c"addAction", c"(ILjava/lang/CharSequence;Landroid/app/PendingIntent;)Landroid/app/Notification$Builder;", &[int(icon), obj(label.ptr), obj(target.ptr)])
        };
        if closing {
            set(
                c"setOnlyAlertOnce",
                c"(Z)Landroid/app/Notification$Builder;",
                &[flag(true)],
            )?;
        } else {
            if let Some((label, _)) = &note.action {
                button("action", label)?;
            }
            button("stop", &note.stop_label)?;
        }
        self.object(b.ptr, BUILDER, c"build", c"()Landroid/app/Notification;")
    }
    pub(super) fn cleanup_notification(
        &self,
        service: Obj,
        ticket: Ticket,
        title: String,
        deadline: Instant,
    ) -> Result<()> {
        let note = ForegroundNotification::new(title, "VPN 隧道已关闭，正在收尾");
        let note = self.notification(service, ticket, &note, true)?;
        let key = new_key(self.0, "notification")?;
        let manager = self.call(
            service,
            CONTEXT,
            c"getSystemService",
            c"(Ljava/lang/String;)Ljava/lang/Object;",
            &[obj(key.ptr)],
        )?;
        // Serialize only the actual replacement with stopForeground. A late
        // update must not resurrect a removed notification or replace a new one.
        let slot = lock(&ticket.lane.active);
        if slot.as_ref().is_some_and(|s| s.ticket.id == ticket.id) && Instant::now() < deadline {
            self.void(
                manager.ptr,
                c"android/app/NotificationManager",
                c"notify",
                c"(ILandroid/app/Notification;)V",
                &[int(ticket.lane.notification), obj(note.ptr)],
            )?;
        }
        Ok(())
    }
    pub(super) fn foreground(
        &self,
        service: Obj,
        ticket: Ticket,
        note: &ForegroundNotification,
        job: Option<&Job>,
    ) -> Result<()> {
        let lane = ticket.lane;
        let note = self.notification(service, ticket, note, job.is_none())?;
        // The manifest can declare several types but each start must select
        // only the active one (e.g. playback must not require microphone).
        if let Some(Job::Other(kind, _)) = job {
            let api = self.0.android_api_level()?;
            if api >= 29 {
                let mask = match kind {
                    ServiceType::DataSync => 1,
                    ServiceType::MediaPlayback => 2,
                    ServiceType::Microphone if api >= 30 => 128,
                    ServiceType::Microphone => 0,
                    ServiceType::SpecialUse if api >= 34 => 1 << 30,
                    ServiceType::SpecialUse => 0,
                };
                return self.void(
                    service,
                    SERVICE,
                    c"startForeground",
                    c"(ILandroid/app/Notification;I)V",
                    &[int(lane.notification), obj(note.ptr), int(mask)],
                );
            }
        }
        self.void(
            service,
            SERVICE,
            c"startForeground",
            c"(ILandroid/app/Notification;)V",
            &[int(lane.notification), obj(note.ptr)],
        )
    }
}
