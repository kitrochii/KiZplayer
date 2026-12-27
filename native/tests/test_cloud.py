import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import AsyncMock, Mock, patch


def setUpModule():
    global cloud
    data = unittest.enterModuleContext(tempfile.TemporaryDirectory())
    unittest.enterModuleContext(patch.dict(os.environ, KIZ_DATA=data))
    import cloud

    root = Path(data)
    unittest.enterModuleContext(
        patch.multiple(cloud, DATA=root, TOKEN=root / "telegram.bin", BASE=root / "telegram-base.json")
    )


class CloudTests(unittest.TestCase):
    def test_merge(self):
        a, b, c, d = [dict(source="yt", id=n) for n in "abcd"]

        def doc(items):
            return dict(liked=items, lists=[dict(name="Mix", tracks=items)])

        self.assertEqual(cloud.merge(doc([a, b]), doc([a, c]), doc([b, d])), doc([d, c]))

    def test_replacements_merge_per_id_and_reset(self):
        empty = dict(lists=[], liked=[])
        a, b, c = [dict(source="sc", id=str(i)) for i in range(3)]
        base = dict(empty, replacements={"yt:first": a, "yt:second": b})
        local = dict(empty, replacements={"yt:second": b, "sp:third": a})
        remote = dict(empty, replacements={"yt:first": a, "yt:second": c})
        self.assertEqual(cloud.merge(base, local, remote)["replacements"], {"yt:second": c, "sp:third": a})
        for doc in [
            dict(empty, replacements={"file:private": a}),
            dict(empty, replacements={"yt:first": dict(source="file", id="path")}),
            dict(empty, recordings={"sp:first": "sc:../private"}),
        ]:
            with self.assertRaises(ValueError):
                cloud.validate(doc)

    def test_local_files_rejected(self):
        with self.assertRaises(ValueError):
            cloud.validate(dict(liked=[dict(source="file", id="/private/song")], lists=[]))


class TelegramTests(unittest.IsolatedAsyncioTestCase):
    async def test_code_then_two_factor(self):
        client = AsyncMock()
        client.send_code_request.return_value.phone_code_hash = "fixture"
        client.sign_in.side_effect = [cloud.errors.SessionPasswordNeededError(None), True]
        with patch.object(cloud, "prompt", side_effect=["12345", "fixture-password"]) as ask:
            await cloud.login(client, "+1 202 555 0100")
        self.assertEqual([c.args[0] for c in ask.await_args_list], ["code", "password"])
        client.sign_in.assert_awaited_with(password="fixture-password")

    async def test_create_archive_and_reuse(self):
        client = AsyncMock()
        client.iter_dialogs = Mock(return_value=Mock(__aiter__=Mock(return_value=self.empty())))
        client.iter_messages = Mock(side_effect=lambda *a, **kw: self.empty())
        group = Mock(creator=True, megagroup=True, username=None)
        full = Mock(full_chat=Mock(about=cloud.MARK, participants_count=1, linked_chat_id=None))
        client.side_effect = [Mock(chats=[group]), full, full]
        self.assertIs(await cloud.find_group(client), group)
        self.assertTrue(client.await_args_list[0].args[0].megagroup)
        doc = dict(
            lists=[],
            liked=[dict(source="yt", id="A")],
            replacements={"yt:A": dict(source="sc", id="123", artist="Singer", title="Song")},
            recordings={"sc:123": "yt:other"},
        )
        await cloud.sync(client, group, doc)
        client.edit_folder.assert_awaited_with(group, 1)
        media = client.send_file.await_args.args[1]
        self.assertEqual(cloud.json.loads(media.getvalue()), doc)
        msg = Mock(raw_text=cloud.MARK, out=True, id=1)
        msg.file.name = media.name
        msg.file.size = len(media.getvalue())

        async def history(*a, **kw):
            yield msg

        client.iter_messages = history
        client.download_media.return_value = media.getvalue()
        with tempfile.TemporaryDirectory() as tmp, patch.object(cloud, "BASE", Path(tmp) / "base"):
            self.assertEqual(await cloud.sync(client, group, dict(liked=[], lists=[])), doc)
        client.send_file.assert_awaited_once()

    async def empty(self):
        for value in []:
            yield value

    async def test_stop_if_members_added(self):
        client = AsyncMock()
        client.return_value.full_chat = Mock(about=cloud.MARK, participants_count=2, linked_chat_id=None)
        with self.assertRaisesRegex(ValueError, "private"):
            await cloud.check_group(client, Mock(creator=True, megagroup=True, username=None))
