# Counting how many computers use Zohara OS

Zohara OS counts how many computers use it. This page says exactly what that involves.

## What happens

At most once a day, an installed Zohara OS computer downloads a tiny file with a fixed name from Zohara's public
releases on GitHub, the same place its updates come from. The first time in a week, in a month and ever, it downloads one
more such file. There is one set of files for each update channel (stable, beta, alpha).

GitHub counts how often each file was downloaded. **That number is everything Zohara learns.**

## What is not collected

* No identifier of the computer or the person, not even a random one.
* No name, e-mail address, account, location, language or time zone.
* Nothing about the hardware, the installed programs or what you do.
* Zohara receives no IP address. GitHub, which serves the file, sees the connection as it does for every update
  download; its handling is described in GitHub's own privacy statement.

The request carries only the file's name and the program name `zohara-count`. The only thing kept on your computer is
the date it was last counted, in `/var/lib/zohara-active-count/`.

## How to read the numbers

The download counts are public: anyone can see them on the releases page of `Zohaib8090/zohara-packages`, release
`countme`. A computer that is switched off or offline all day is not counted that day. Two computers count twice. A
reinstalled computer counts as new. Test machines and virtual machines are counted too.

## On your computer

There is no switch for it in Settings. It is an ordinary, small shell script that anyone can read:
`/usr/lib/zohara/zohara-active-count`, started by the systemd timer `zohara-active-count.timer`. The live USB system is
not counted.
