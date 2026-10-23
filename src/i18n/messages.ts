// SPDX-License-Identifier: GPL-3.0-or-later

/** Plural forms keyed by `Intl.PluralRules` categories; `other` is always required. */
export type Plural = Partial<Record<Intl.LDMLPluralRule, string>> & { other: string };

const en = {
  "app.title": "Spotless",
  "nav.library": "Library",
  "library.title": "Tracks",
  "library.loading": "Loading the library…",
  "library.empty": "Your library is empty",
  "library.emptyHint": "Importing music arrives in a later version.",
  "library.unavailable": "The library could not be opened.",
  "library.locked": "The library is open in another Spotless window. Close it and start the app again.",
  "library.tooNew": "The library was written by a newer version of Spotless. Update the app to open it.",
  "library.column.title": "Title",
  "library.column.artist": "Artist",
  "library.column.album": "Album",
  "library.column.format": "Format",
  "library.column.duration": "Duration",
  "library.play": "Play {title}",
  "track.unknownArtist": "Unknown artist",
  "track.unknownTitle": "Unknown track",
  "player.label": "Player",
  "player.nothingPlaying": "Nothing is playing",
  "player.play": "Play",
  "player.pause": "Pause",
  "player.next": "Next track",
  "player.previous": "Previous track",
  "player.shuffle": "Shuffle",
  "player.repeat.off": "Repeat is off",
  "player.repeat.all": "Repeat the queue",
  "player.repeat.one": "Repeat the track",
  "player.position": "Position",
  "player.positionValue": "{position} of {duration}",
  "player.volume": "Volume",
  "format.kbps": "{value} kbps",
  "format.khz": "{value} kHz",
  "player.unavailable": "Playback is unavailable",
  "player.error.fileMissing": "The file of this track is missing",
  "player.error.unsupportedFormat": "This format cannot be played",
  "player.error.decodeFailed": "The file is damaged and cannot be played",
  "player.error.deviceUnavailable": "No audio output device is available",
  "queue.title": "Queue",
  "queue.show": "Show the queue",
  "queue.hide": "Hide the queue",
  "queue.nowPlaying": "Now playing",
  "queue.next": "Next up",
  "queue.empty": "The queue is empty",
  "queue.remove": "Remove {title} from the queue",
  "settings.theme": "Theme",
  "settings.theme.system": "System",
  "settings.theme.light": "Light",
  "settings.theme.dark": "Dark",
  "settings.language": "Language",
} as const;

export type MessageKey = keyof typeof en;
export type Messages = Record<MessageKey, string>;

export interface PluralMessages {
  "queue.more": Plural;
  "player.volumeValue": Plural;
}

const ru: Messages = {
  "app.title": "Spotless",
  "nav.library": "Медиатека",
  "library.title": "Треки",
  "library.loading": "Загрузка медиатеки…",
  "library.empty": "Медиатека пуста",
  "library.emptyHint": "Импорт музыки появится в следующей версии.",
  "library.unavailable": "Не удалось открыть медиатеку.",
  "library.locked": "Медиатека открыта в другом окне Spotless. Закройте его и запустите приложение снова.",
  "library.tooNew": "Медиатека создана более новой версией Spotless. Обновите приложение, чтобы открыть её.",
  "library.column.title": "Название",
  "library.column.artist": "Исполнитель",
  "library.column.album": "Альбом",
  "library.column.format": "Формат",
  "library.column.duration": "Длительность",
  "library.play": "Воспроизвести {title}",
  "track.unknownArtist": "Неизвестный исполнитель",
  "track.unknownTitle": "Неизвестный трек",
  "player.label": "Плеер",
  "player.nothingPlaying": "Ничего не играет",
  "player.play": "Воспроизвести",
  "player.pause": "Пауза",
  "player.next": "Следующий трек",
  "player.previous": "Предыдущий трек",
  "player.shuffle": "Перемешать",
  "player.repeat.off": "Повтор выключен",
  "player.repeat.all": "Повторять очередь",
  "player.repeat.one": "Повторять трек",
  "player.position": "Позиция",
  "player.positionValue": "{position} из {duration}",
  "player.volume": "Громкость",
  "format.kbps": "{value} кбит/с",
  "format.khz": "{value} кГц",
  "player.unavailable": "Воспроизведение недоступно",
  "player.error.fileMissing": "Файл этого трека не найден",
  "player.error.unsupportedFormat": "Этот формат не воспроизводится",
  "player.error.decodeFailed": "Файл поврежден и не воспроизводится",
  "player.error.deviceUnavailable": "Нет доступного устройства вывода звука",
  "queue.title": "Очередь",
  "queue.show": "Показать очередь",
  "queue.hide": "Скрыть очередь",
  "queue.nowPlaying": "Сейчас играет",
  "queue.next": "Далее",
  "queue.empty": "Очередь пуста",
  "queue.remove": "Убрать {title} из очереди",
  "settings.theme": "Тема",
  "settings.theme.system": "Системная",
  "settings.theme.light": "Светлая",
  "settings.theme.dark": "Темная",
  "settings.language": "Язык",
};

const enPlurals: PluralMessages = {
  "queue.more": { one: "and {count} more track", other: "and {count} more tracks" },
  "player.volumeValue": { one: "{count} percent", other: "{count} percent" },
};

const ruPlurals: PluralMessages = {
  "queue.more": {
    one: "и еще {count} трек",
    few: "и еще {count} трека",
    many: "и еще {count} треков",
    other: "и еще {count} трека",
  },
  "player.volumeValue": {
    one: "{count} процент",
    few: "{count} процента",
    many: "{count} процентов",
    other: "{count} процента",
  },
};

export const LOCALES = ["ru", "en"] as const;
export type Locale = (typeof LOCALES)[number];

export const catalogs: Record<Locale, { messages: Messages; plurals: PluralMessages; name: string }> = {
  en: { messages: en, plurals: enPlurals, name: "English" },
  ru: { messages: ru, plurals: ruPlurals, name: "Русский" },
};
