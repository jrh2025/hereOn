import React, { useEffect, useState } from 'react';
import {
  Briefcase,
  Cake,
  Camera,
  Check,
  Eye,
  EyeOff,
  Globe,
  Heart,
  Image as ImageIcon,
  Link2,
  MapPin,
  Phone,
  ShieldCheck,
  Trash2,
  User,
} from 'lucide-react';
import { api } from '../api';
import { useI18n, type TranslationKey } from '../i18n';
import { compressImageFile } from '../mediaUtils';
import type { IdentityInfo, ProfileDetails } from '../types';
import { Avatar } from './Avatar';

interface Props {
  identity: IdentityInfo;
  onProfileUpdated: (id: IdentityInfo) => void;
  onToast: (msg: string) => void;
}

type EditableTextFieldKey = Exclude<
  keyof ProfileDetails,
  'avatar_media_id' | 'cover_media_id'
>;

const FIELD_CONFIG: {
  key: EditableTextFieldKey;
  labelKey: TranslationKey;
  placeholderKey: TranslationKey;
  multiline?: boolean;
  icon: React.FC<{ className?: string }>;
}[] = [
  {
    key: 'bio',
    labelKey: 'about.bioLabel',
    placeholderKey: 'about.bioPlaceholder',
    multiline: true,
    icon: User,
  },
  {
    key: 'location',
    labelKey: 'about.locationLabel',
    placeholderKey: 'about.locationPlaceholder',
    icon: MapPin,
  },
  {
    key: 'birthday',
    labelKey: 'about.birthdayLabel',
    placeholderKey: 'about.birthdayPlaceholder',
    icon: Cake,
  },
  {
    key: 'occupation',
    labelKey: 'about.occupationLabel',
    placeholderKey: 'about.occupationPlaceholder',
    icon: Briefcase,
  },
  {
    key: 'interests',
    labelKey: 'about.interestsLabel',
    placeholderKey: 'about.interestsPlaceholder',
    icon: Heart,
  },
  {
    key: 'website',
    labelKey: 'about.websiteLabel',
    placeholderKey: 'about.websitePlaceholder',
    icon: Link2,
  },
  {
    key: 'contact',
    labelKey: 'about.contactLabel',
    placeholderKey: 'about.contactPlaceholder',
    icon: Phone,
  },
];

function buildInitialProfile(identity: IdentityInfo): ProfileDetails {
  const src = identity.profile;
  return {
    bio: src?.bio ?? { value: identity.bio || '', visible: true },
    location: src?.location ?? { value: '', visible: true },
    birthday: src?.birthday ?? { value: '', visible: false },
    occupation: src?.occupation ?? { value: '', visible: true },
    interests: src?.interests ?? { value: '', visible: true },
    website: src?.website ?? { value: '', visible: true },
    contact: src?.contact ?? { value: '', visible: false },
    avatar_media_id: src?.avatar_media_id ?? null,
    cover_media_id: src?.cover_media_id ?? null,
  };
}

export const AboutMePanel: React.FC<Props> = ({
  identity,
  onProfileUpdated,
  onToast,
}) => {
  const { t } = useI18n();
  const [displayName, setDisplayName] = useState(identity.display_name);
  const [profile, setProfile] = useState<ProfileDetails>(() => buildInitialProfile(identity));
  const [previewMode, setPreviewMode] = useState(false);
  const [saving, setSaving] = useState(false);
  const [mediaProgress, setMediaProgress] = useState<number | null>(null);

  useEffect(() => {
    setDisplayName(identity.display_name);
    setProfile(buildInitialProfile(identity));
  }, [identity]);

  const updateFieldValue = (key: EditableTextFieldKey, value: string) => {
    setProfile((prev) => ({
      ...prev,
      [key]: { ...prev[key], value },
    }));
  };

  const toggleFieldVisibility = (key: EditableTextFieldKey) => {
    setProfile((prev) => ({
      ...prev,
      [key]: { ...prev[key], visible: !prev[key].visible },
    }));
  };

  const handleUploadAvatar = async (fileList: FileList | null) => {
    const file = fileList?.[0];
    if (!file) return;
    setMediaProgress(10);
    try {
      const processed = await compressImageFile(file, {
        maxWidth: 512,
        maxHeight: 512,
        quality: 0.85,
        squareCrop: true,
      });
      const updated = await api.uploadAvatar(processed, (pct) => setMediaProgress(pct));
      onProfileUpdated(updated);
      onToast(t('about.avatarUpdated'));
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('about.avatarFailed'));
    } finally {
      setMediaProgress(null);
    }
  };

  const handleUploadCover = async (fileList: FileList | null) => {
    const file = fileList?.[0];
    if (!file) return;
    setMediaProgress(10);
    try {
      const processed = await compressImageFile(file, {
        maxWidth: 1440,
        maxHeight: 720,
        quality: 0.82,
      });
      const updated = await api.uploadCover(processed, (pct) => setMediaProgress(pct));
      onProfileUpdated(updated);
      onToast(t('about.coverUpdated'));
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('about.coverFailed'));
    } finally {
      setMediaProgress(null);
    }
  };

  const handleSave = async (e: React.FormEvent) => {
    e.preventDefault();
    if (!displayName.trim()) {
      onToast(t('about.nameRequired'));
      return;
    }
    setSaving(true);
    try {
      const publicBio = profile.bio.visible ? profile.bio.value : '';
      const payload: ProfileDetails = {
        ...profile,
        avatar_media_id: identity.profile?.avatar_media_id ?? profile.avatar_media_id ?? null,
        cover_media_id: identity.profile?.cover_media_id ?? profile.cover_media_id ?? null,
      };
      const updated = await api.updateProfile(displayName.trim(), publicBio, payload);
      onProfileUpdated(updated);
      onToast(t('about.savedToast'));
    } catch (err) {
      onToast(err instanceof Error ? err.message : t('about.saveFailed'));
    } finally {
      setSaving(false);
    }
  };

  const visibleEntries = FIELD_CONFIG.filter(
    (cfg) => profile[cfg.key].visible && profile[cfg.key].value.trim().length > 0,
  );
  const avatarId = identity.profile?.avatar_media_id ?? profile.avatar_media_id;
  const coverId = identity.profile?.cover_media_id ?? profile.cover_media_id;

  return (
    <div className="space-y-4">
      <section className="rounded-3xl border border-[var(--border)] bg-[var(--surface)] overflow-hidden">
        {/* 封面相片橫幅 */}
        <div className="relative h-36 sm:h-44 bg-gradient-to-r from-[var(--accent)]/25 via-amber-500/15 to-emerald-500/20">
          {coverId && (
            <img
              src={`/api/media/${encodeURIComponent(coverId)}`}
              alt={t('about.coverAlt')}
              className="w-full h-full object-cover"
            />
          )}
          <div className="absolute bottom-2.5 right-2.5 flex items-center gap-1.5">
            <label className="inline-flex items-center gap-1 rounded-xl bg-black/60 hover:bg-black/75 text-white px-2.5 py-1.5 text-xs font-medium cursor-pointer">
              <ImageIcon className="w-3.5 h-3.5" />
              <span>{t('about.changeCover')}</span>
              <input
                type="file"
                accept="image/*"
                onChange={(e) => {
                  void handleUploadCover(e.target.files);
                  e.target.value = '';
                }}
                className="hidden"
              />
            </label>
            {coverId && (
              <button
                type="button"
                onClick={async () => {
                  const updated = await api.deleteCover();
                  onProfileUpdated(updated);
                  onToast(t('about.coverRemoved'));
                }}
                className="p-1.5 rounded-xl bg-black/60 hover:bg-red-600 text-white cursor-pointer"
                title={t('about.removeCover')}
              >
                <Trash2 className="w-3.5 h-3.5" />
              </button>
            )}
          </div>
        </div>

        <div className="p-5 space-y-4">
          {mediaProgress !== null && (
            <div className="space-y-1">
              <div className="flex justify-between text-[11px] text-[var(--text-muted)]">
                <span>{t('about.uploadingMedia')}</span>
                <span>{mediaProgress}%</span>
              </div>
              <div className="h-1.5 rounded-full bg-[var(--surface-muted)] overflow-hidden">
                <div
                  className="h-full bg-[var(--accent)] transition-all"
                  style={{ width: `${mediaProgress}%` }}
                />
              </div>
            </div>
          )}

          <div className="flex flex-wrap items-center justify-between gap-3 -mt-12 sm:-mt-14">
            <div className="flex items-end gap-3 min-w-0">
              <div className="relative shrink-0">
                <Avatar
                  name={displayName || identity.display_name}
                  avatarMediaId={avatarId}
                  sizeClass="w-20 h-20 border-4 border-[var(--surface)] shadow-sm"
                  textClass="text-2xl"
                />
                <label
                  title={t('about.changeAvatarTitle')}
                  className="absolute -bottom-1 -right-1 w-7 h-7 rounded-full bg-[var(--accent)] text-white flex items-center justify-center shadow cursor-pointer hover:opacity-90"
                >
                  <Camera className="w-3.5 h-3.5" />
                  <input
                    type="file"
                    accept="image/*"
                    onChange={(e) => {
                      void handleUploadAvatar(e.target.files);
                      e.target.value = '';
                    }}
                    className="hidden"
                  />
                </label>
              </div>
              <div className="min-w-0 pt-10">
                <h1 className="font-bold text-lg truncate">{displayName || identity.display_name}</h1>
                <div className="flex items-center gap-2">
                  <p className="text-xs text-[var(--text-muted)] flex items-center gap-1">
                    <ShieldCheck className="w-3.5 h-3.5 text-[var(--verified)]" />
                    {t('about.privacyTag')}
                  </p>
                  {avatarId && (
                    <button
                      type="button"
                      onClick={async () => {
                        const updated = await api.deleteAvatar();
                        onProfileUpdated(updated);
                        onToast(t('about.avatarRemoved'));
                      }}
                      className="text-[11px] text-[var(--text-muted)] hover:text-red-600 underline cursor-pointer"
                    >
                      {t('about.removeAvatar')}
                    </button>
                  )}
                </div>
              </div>
            </div>

            <div className="flex items-center gap-1.5 rounded-xl bg-[var(--surface-muted)] p-1 mt-2 sm:mt-8">
              <button
                type="button"
                onClick={() => setPreviewMode(false)}
                className={`rounded-lg px-3 py-1.5 text-xs font-semibold cursor-pointer transition ${
                  !previewMode ? 'bg-[var(--surface)] text-[var(--text)] shadow-2xs' : 'text-[var(--text-muted)]'
                }`}
              >
                {t('about.editTab')}
              </button>
              <button
                type="button"
                onClick={() => setPreviewMode(true)}
                className={`inline-flex items-center gap-1 rounded-lg px-3 py-1.5 text-xs font-semibold cursor-pointer transition ${
                  previewMode ? 'bg-[var(--surface)] text-[var(--accent)] shadow-2xs' : 'text-[var(--text-muted)]'
                }`}
              >
                <Globe className="w-3.5 h-3.5" />
                {t('about.previewTab')}
              </button>
            </div>
          </div>

          {previewMode ? (
            <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-4 space-y-3">
              <p className="text-xs font-semibold text-[var(--accent)] flex items-center gap-1.5">
                <Eye className="w-3.5 h-3.5" />
                {t('about.previewDesc')}
              </p>
              {visibleEntries.length === 0 ? (
                <p className="text-xs text-[var(--text-muted)] py-3 text-center">
                  {t('about.previewEmpty')}
                </p>
              ) : (
                <div className="space-y-2.5">
                  {visibleEntries.map((cfg) => {
                    const Icon = cfg.icon;
                    const val = profile[cfg.key].value.trim();
                    return (
                      <div key={cfg.key} className="flex items-start gap-2.5 text-sm">
                        <Icon className="w-4 h-4 text-[var(--accent)] mt-0.5 shrink-0" />
                        <div className="min-w-0">
                          <p className="text-[11px] font-medium text-[var(--text-muted)]">
                            {t(cfg.labelKey)}
                          </p>
                          {cfg.key === 'website' && /^https?:\/\//i.test(val) ? (
                            <a
                              href={val}
                              target="_blank"
                              rel="noopener noreferrer"
                              className="text-[var(--accent)] underline break-all"
                            >
                              {val}
                            </a>
                          ) : (
                            <p className="whitespace-pre-wrap break-words">{val}</p>
                          )}
                        </div>
                      </div>
                    );
                  })}
                </div>
              )}
            </div>
          ) : (
            <form onSubmit={handleSave} className="space-y-3.5">
              <div className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5 space-y-1.5">
                <div className="flex items-center justify-between gap-2">
                  <label className="text-xs font-semibold">{t('about.displayNameLabel')}</label>
                  <span className="inline-flex items-center gap-1 rounded-full bg-emerald-500/12 px-2.5 py-0.5 text-[11px] font-medium text-emerald-700 dark:text-emerald-300">
                    <Eye className="w-3 h-3" />
                    {t('about.displayNamePublic')}
                  </span>
                </div>
                <input
                  type="text"
                  value={displayName}
                  onChange={(e) => setDisplayName(e.target.value)}
                  placeholder={t('about.displayNamePlaceholder')}
                  className="w-full rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-sm outline-none focus:border-[var(--accent)]"
                />
              </div>

              {FIELD_CONFIG.map((cfg) => {
                const Icon = cfg.icon;
                const field = profile[cfg.key];
                return (
                  <div
                    key={cfg.key}
                    className="rounded-2xl border border-[var(--border)] bg-[var(--bg)] p-3.5 space-y-2"
                  >
                    <div className="flex items-center justify-between gap-2">
                      <label className="text-xs font-semibold flex items-center gap-1.5">
                        <Icon className="w-3.5 h-3.5 text-[var(--accent)]" />
                        {t(cfg.labelKey)}
                      </label>
                      <button
                        type="button"
                        onClick={() => toggleFieldVisibility(cfg.key)}
                        className={`inline-flex items-center gap-1 rounded-full px-2.5 py-1 text-[11px] font-medium border cursor-pointer transition ${
                          field.visible
                            ? 'border-emerald-500/40 bg-emerald-500/12 text-emerald-700 dark:text-emerald-300'
                            : 'border-[var(--border)] bg-[var(--surface-muted)] text-[var(--text-muted)]'
                        }`}
                      >
                        {field.visible ? (
                          <>
                            <Eye className="w-3 h-3" />
                            <span>{t('about.visibleToFriends')}</span>
                          </>
                        ) : (
                          <>
                            <EyeOff className="w-3 h-3" />
                            <span>{t('about.hiddenSelfOnly')}</span>
                          </>
                        )}
                      </button>
                    </div>

                    {cfg.multiline ? (
                      <textarea
                        value={field.value}
                        onChange={(e) => updateFieldValue(cfg.key, e.target.value)}
                        rows={3}
                        placeholder={t(cfg.placeholderKey)}
                        className="w-full rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-sm outline-none focus:border-[var(--accent)]"
                      />
                    ) : (
                      <input
                        type="text"
                        value={field.value}
                        onChange={(e) => updateFieldValue(cfg.key, e.target.value)}
                        placeholder={t(cfg.placeholderKey)}
                        className="w-full rounded-xl border border-[var(--border)] bg-[var(--surface)] px-3 py-2 text-sm outline-none focus:border-[var(--accent)]"
                      />
                    )}
                  </div>
                );
              })}

              <button
                type="submit"
                disabled={saving}
                data-testid="save-about-me-btn"
                className="w-full inline-flex items-center justify-center gap-1.5 rounded-2xl bg-[var(--accent)] hover:bg-[var(--accent-hover)] text-white font-semibold py-3 text-sm cursor-pointer disabled:opacity-60 transition"
              >
                <Check className="w-4 h-4" />
                {saving ? t('about.savingBtn') : t('about.saveBtn')}
              </button>
            </form>
          )}
        </div>
      </section>
    </div>
  );
};
